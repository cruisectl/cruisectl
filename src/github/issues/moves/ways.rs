//! Where an issue can go, for a form that asks before the move.

use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::{is_still, look, unreadable_project};
use crate::domain::StoryKey;
use crate::github::error::Failed;
use crate::github::issues::project::{Choice, Project};
use crate::github::issues::status::Preview;
use crate::github::issues::talk::{READ, no_issue, place};
use crate::github::prs::Answer;
use crate::github::reader::Reader;
use crate::ports::StoryWays;

const WHICH_ISSUE: &str = "query WhichIssue($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) { issue(number: $number) { id } }
}";

#[derive(Deserialize)]
struct Asked {
    issue: Option<Issue>,
}

#[derive(Deserialize)]
struct Issue {
    id: String,
}

/// GitHub has no workflow, so an issue can go wherever it can be. The statuses are those of
/// the board: the choices of the Project, or else what the issue itself can have.
pub(in crate::github::issues) async fn read(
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
            field.map_err(|error| unreadable_project(name, error))?
        }
        None => None,
    };
    let variables = json!({"owner": owner, "name": name, "number": number});
    let asked = on.ask::<Answer<Asked>>(WHICH_ISSUE, variables).await?;
    let (answer, missing) = asked.split();
    let issue = answer.repository.issue;
    let issue = issue.ok_or_else(|| no_issue(missing.as_ref()))?;
    let (now, missing) = look(&on, preview, field.as_ref(), &issue.id).await?;
    is_still(key, &now.key())?;
    let missing = missing.as_ref();
    let (now, all) = match &field {
        Some(field) => {
            let all = field.choices.iter().map(Choice::shown).collect();
            (now.card(field, missing, key)?.now, Some(all))
        }
        None => (now.own(missing)?.0, now.own_statuses()),
    };
    Ok(StoryWays {
        now,
        statuses: all.clone(),
        ways: all,
    })
}

#[cfg(test)]
mod tests;
