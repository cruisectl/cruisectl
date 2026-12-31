//! Which statuses a story can have, and where the user may move it now.

use serde_json::Value;

use super::client::Client;
use super::details::path;
use super::moves::is_usable;
use super::wire::{ends_all, list, number, text, unexpected};
use crate::domain::{Status, StatusId, StoryKey};
use crate::ports::{PortError, StoryWays};

/// The ways depend on the status, so that is read after them. If somebody moves the story
/// in between, they don't lead away from where it is, and the move itself looks again.
pub(super) async fn read(client: &Client, key: &StoryKey) -> Result<StoryWays, PortError> {
    let path = path(key)?;
    let mut ways = known(ways(client, &path).await)?;
    let query = [("fields", "status,project,issuetype")];
    let story: Value = client.get(&path, &query).await?;
    let now = status(&story["fields"]["status"]).ok_or_else(unexpected)?;
    // A way from every status leads to this one too, and Jira doesn't call it looped.
    if let Some(ways) = &mut ways {
        ways.retain(|to| to.id != now.id);
    }
    let statuses = known(of_kind(client, &story["fields"]).await)?;
    Ok(StoryWays {
        now,
        statuses,
        ways,
        stuck: None,
    })
}

/// `None` if only this can't be read, such as without the permission for it.
fn known<T>(read: Result<T, PortError>) -> Result<Option<T>, PortError> {
    match read {
        Err(why) if ends_all(&why) => Err(why),
        read => Ok(read.ok()),
    }
}

/// Jira leaves out those that the user may not go.
async fn ways(client: &Client, story: &str) -> Result<Vec<Status>, PortError> {
    let path = format!("{story}/transitions");
    let mut found: Value = client.get(&path, &[]).await?;
    let mut all = list(&mut found, "/transitions")?;
    all.retain(is_usable);
    statuses(all.iter().map(|way| &way["to"]))
}

/// The statuses in the workflow of its work type.
async fn of_kind(client: &Client, story: &Value) -> Result<Vec<Status>, PortError> {
    let id = |field: &str| number(&story[field]["id"]).ok_or_else(unexpected);
    let (project, kind) = (id("project")?, id("issuetype")?);
    let path = format!("/rest/api/3/project/{project}/statuses");
    let mut kinds: Value = client.get(&path, &[]).await?;
    let mut kinds = list(&mut kinds, "")?.into_iter();
    let its = kinds.find(|its| number(&its["id"]) == Some(kind));
    let its = list(&mut its.ok_or_else(unexpected)?, "/statuses")?;
    statuses(its.iter())
}

/// One that is missing could be the one that somebody looks for, so an unreadable one
/// spoils them all.
fn statuses<'a>(all: impl Iterator<Item = &'a Value>) -> Result<Vec<Status>, PortError> {
    let all: Option<Vec<Status>> = all.map(status).collect();
    all.ok_or_else(unexpected)
}

fn status(status: &Value) -> Option<Status> {
    Some(Status {
        id: StatusId(text(&status["id"])?),
        name: text(&status["name"]).unwrap_or_default(),
    })
}
