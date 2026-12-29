//! Where an issue can go, for a form that asks before the move.

use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::{Aim, is_still, look, unreadable_project};
use crate::domain::StoryKey;
use crate::github::error::Failed;
use crate::github::issues::project::{Choice, Project};
use crate::github::issues::status::{Preview, is_unknown_field};
use crate::github::issues::talk::{READ, no_issue, place};
use crate::github::prs::Answer;
use crate::github::reader::Reader;
use crate::ports::{StoryWays, Stuck};

macro_rules! which {
    ($right:expr) => {
        concat!(
            "query WhichIssue($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) { issue(number: $number) { id ",
            $right,
            " } }
}"
        )
    };
}

const WHICH_ISSUE: &str = which!("");
/// Part of the preview, and apart from its other fields. If only this one goes away, the issue
/// still has its statuses.
const WHICH_WITH_RIGHT: &str = which!("viewerCanSetStatus");

#[derive(Deserialize)]
struct Asked {
    issue: Option<Issue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Issue {
    id: String,
    viewer_can_set_status: Option<bool>,
}

/// GitHub has no workflow, so an issue can go wherever it can be. The statuses are those of
/// the board: the choices of the Project, or else what the issue itself can have.
/// Nothing is moved here, so no error may say that something wasn't.
pub(in crate::github::issues) async fn read(
    on: &Reader,
    preview: &Preview,
    project: Option<&str>,
    key: &StoryKey,
) -> Result<StoryWays, Failed> {
    match ways(on, preview, project, key).await {
        Err(Failed::NotFound) => {
            let why = format!("{key}: not found, or your login may not see it.");
            Err(Failed::Refused(why))
        }
        ways => ways,
    }
}

async fn ways(
    on: &Reader,
    preview: &Preview,
    project: Option<&str>,
    key: &StoryKey,
) -> Result<StoryWays, Failed> {
    let (owner, name, number) = place(key)?;
    let on = on.until(Instant::now() + READ);
    let field = match project {
        Some(name) => {
            let project = Project {
                on: &on,
                preview,
                name,
            };
            let field = project.status_field().await;
            field.map_err(|error| unreadable_project(name, error, Aim::Look))?
        }
        None => None,
    };
    let variables = json!({"owner": owner, "name": name, "number": number});
    let asked = match on
        .ask::<Answer<Asked>>(WHICH_WITH_RIGHT, variables.clone())
        .await
    {
        Err(Failed::Refused(why)) if is_unknown_field(&why) => {
            on.ask(WHICH_ISSUE, variables).await?
        }
        asked => asked?,
    };
    let (answer, missing) = asked.split();
    let issue = answer.repository.issue;
    let issue = issue.ok_or_else(|| no_issue(missing.as_ref()))?;
    let (now, missing) = look(&on, preview, field.as_ref(), &issue.id).await?;
    is_still(key, &now.key(), Aim::Look)?;
    let missing = missing.as_ref();
    let (now, all, stuck) = match &field {
        Some(field) => {
            let all = field.choices.iter().map(Choice::shown).collect();
            let what = format!("the Project {}", project.unwrap_or_default());
            let stuck = field.is_locked.then(|| not_allowed(&what, key));
            (
                now.card(field, missing, (key, Aim::Look))?.now,
                Some(all),
                stuck,
            )
        }
        None => {
            let own = now.own(missing)?.0;
            let is_locked = issue.viewer_can_set_status == Some(false);
            let stuck = if now.has_statuses() {
                is_locked.then(|| not_allowed("the status of this issue", key))
            } else {
                Some(Stuck::NoStatuses)
            };
            (own, now.own_statuses(), stuck)
        }
    };
    Ok(StoryWays {
        now,
        statuses: all.clone(),
        ways: all,
        stuck,
    })
}

fn not_allowed(what: &str, key: &StoryKey) -> Stuck {
    Stuck::NotAllowed(format!(
        "Your login may not change {what}, so cruisectl leaves {key} where it is. Somebody who \
         may has to move it."
    ))
}

#[cfg(test)]
mod tests;
