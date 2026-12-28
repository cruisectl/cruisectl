//! Moves an issue to another column.
//!
//! What a column stands for depends on the board: a choice in the Project, a status of
//! GitHub's own, or only open and closed. GitHub has no way to say "only if it's still
//! where I read it", so that is read right before the change.

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::list::{Nodes, key};
use super::project::{self, Choice, Project, StatusField, value};
use super::status::{self, Planning, Preview, Without, with_and_without_preview};
use super::talk::{FRESH, READ};
use super::{is_closed_to_us, refused, why};
use crate::domain::{Status, StatusId, StoryKey};
use crate::github::answer::Missing;
use crate::github::cloud::of_change;
use crate::github::error::{Failed, unreadable};
use crate::github::reader::{Hands, Reader};
use crate::ports::{PortError, StatusMove};

const NOT_SAID: &str = "GitHub didn't say where this issue is now, so it wasn't moved.";
const UNKNOWN_CHOICE: &str = "The Project doesn't have this column any more. Sync to see its \
                              columns.";
const CLOSED: &str = "This issue is closed, so without a status it would count as done. Reopen it \
                      on GitHub first.";
const STAYS: &str = "GitHub can't take the status away from an issue again. Move it to another \
                     column.";
const DUPLICATE: &str = "GitHub wants to know which issue it repeats. Close it as a duplicate on \
                         GitHub.";

macro_rules! place {
    ($of_repo:expr, $of_issue:expr) => {
        concat!(
            "query WhereIs($id: ID!, $field: String!, $hasField: Boolean!) {
  node(id: $id) { ...on Issue {
    number state stateReason
    ",
            $of_issue,
            "
    repository { nameWithOwner ",
            $of_repo,
            " }
    projectItems(first: 100, includeArchived: false) @include(if: $hasField) {
      totalCount
      nodes {
        id
        project { id }
        choice: fieldValueByName(name: $field) {
          ...on ProjectV2ItemFieldSingleSelectValue { optionId name }
          ...on ProjectV2ItemIssueFieldValue { issueFieldValue {
            ...on IssueFieldSingleSelectValue { optionId name }
          } }
        }
      }
    }
  } }
}"
        )
    };
}

const PLACE: [&str; 2] = with_and_without_preview!(place);

const SET_STATUS: &str = concat!(
    "mutation SetStatus($issue: ID!, $status: ID!) {
  made: setIssueStatus(input: {issueId: $issue, statusId: $status}) {
    issue { state stateReason ",
    status::status!(),
    " }
  }
}"
);
const CLOSE: &str = "mutation Close($issue: ID!, $reason: IssueClosedStateReason!) {
  made: closeIssue(input: {issueId: $issue, stateReason: $reason}) {
    issue { state stateReason }
  }
}";
const REOPEN: &str = "mutation Reopen($issue: ID!) {
  made: reopenIssue(input: {issueId: $issue}) { issue { state stateReason } }
}";
const CHOOSE: &str = "mutation Choose(
  $project: ID!, $item: ID!, $field: ID!, $choice: String!
) {
  made: updateProjectV2ItemFieldValue(input: {
    projectId: $project, itemId: $item, fieldId: $field, value: {singleSelectOptionId: $choice}
  }) { projectV2Item { id } }
}";
const CLEAR: &str = "mutation Clear($project: ID!, $item: ID!, $field: ID!) {
  made: clearProjectV2ItemFieldValue(input: {
    projectId: $project, itemId: $item, fieldId: $field
  }) { projectV2Item { id } }
}";

#[derive(Deserialize)]
struct Answer {
    node: Option<Now>,
}

/// The issue as GitHub has it now.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Now {
    number: u64,
    state: String,
    state_reason: Option<String>,
    status: Option<Planning>,
    repository: Repo,
    project_items: Option<Items>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    name_with_owner: String,
    /// `None` without the preview.
    planning_statuses: Option<Nodes<Planning>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Items {
    total_count: usize,
    nodes: Vec<Option<Item>>,
}

/// The place of the issue in one Project.
#[derive(Deserialize)]
struct Item {
    id: String,
    project: InProject,
    choice: Option<Value>,
}

#[derive(Deserialize)]
struct InProject {
    id: String,
}

/// What a change of the issue itself made of it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Changed {
    state: String,
    state_reason: Option<String>,
    status: Option<Planning>,
}

/// Where the issue is, and how it gets to where it should go.
struct Plan {
    now: Status,
    way: Result<Way, Failed>,
}

/// One change at GitHub that brings the issue there.
enum Way {
    Status(String),
    Close {
        reason: &'static str,
        without: Without,
    },
    Reopen {
        without: Without,
    },
    /// On the Project. `to` is where the issue is then.
    Choice {
        project: String,
        item: String,
        field: String,
        /// `None` takes the choice away.
        choice: Option<StatusId>,
        to: Status,
    },
}

/// Moves the issue if it is still where the user saw it, and says where it is then.
pub(super) async fn make(
    hands: &Hands<'_>,
    preview: &Preview,
    project: Option<&str>,
    change: &StatusMove,
) -> Result<Status, PortError> {
    let on = hands.reader().until(Instant::now() + READ);
    let not_sent = |failed: Failed| of_change(failed.before_change());
    let field = match project {
        Some(name) => field_of(&on, preview, name).await.map_err(not_sent)?,
        None => None,
    };
    let plan = plan(&on, preview, field.as_ref(), change).await;
    let latest = Instant::now() + FRESH;
    let Plan { now, way } = plan.map_err(not_sent)?;
    if !status::is_same(&now.id, &change.expected) {
        return Err(PortError::Changed { now: now.name });
    }
    if change.to.iter().any(|id| status::is_same(id, &now.id)) {
        return Ok(now);
    }
    let way = way.map_err(not_sent)?;
    let (mutation, variables) = way.request(&change.id.0);
    let sent = hands.change_until(latest, mutation, variables).await;
    let sent = sent.map_err(|error| of_change(project::to_change(error)))?;
    let (mut data, _) = sent.split();
    way.end(data["made"].take()).map_err(of_change)
}

/// The field that makes the columns of the Project. `None` if the statuses of the issues
/// do: the board takes those of the repos if the login may not read the Project.
async fn field_of(
    on: &Reader,
    preview: &Preview,
    name: &str,
) -> Result<Option<StatusField>, Failed> {
    let project = Project { on, preview, name };
    match project.status_field().await {
        Err(error) if is_closed_to_us(&error) => Ok(None),
        field => field,
    }
}

async fn plan(
    on: &Reader,
    preview: &Preview,
    field: Option<&StatusField>,
    change: &StatusMove,
) -> Result<Plan, Failed> {
    let variables = json!({
        "id": change.id.0,
        "field": field.map_or("", |field| &field.name),
        "hasField": field.is_some(),
    });
    let asked = preview.ask::<Answer>(on, PLACE, variables).await?;
    let (answer, missing) = asked.split();
    let missing = missing.as_ref();
    let now = answer
        .node
        .ok_or_else(|| why(missing, "node").unwrap_or(Failed::NotFound))?;
    // The ID goes on to work after somebody has given the issue to another repo.
    let key = key(&now.repository.name_with_owner, now.number);
    if !key.0.eq_ignore_ascii_case(&change.key.0) {
        let old = &change.key;
        let why = format!("{old} is {key} now, so it wasn't moved. Sync to see it.");
        return Err(Failed::Refused(why));
    }
    match field {
        Some(field) => now.on_project(field, missing, change),
        None => now.by_itself(missing, &change.to),
    }
}

impl Now {
    fn is_closed(&self) -> bool {
        self.state == "CLOSED"
    }

    /// The board shows only what the Project says.
    fn on_project(
        self,
        field: &StatusField,
        missing: Option<&Missing>,
        change: &StatusMove,
    ) -> Result<Plan, Failed> {
        let not_said = || Failed::NoAnswer(NOT_SAID.into());
        let without = status::of(None, Without::Status, &self.state, self.reason());
        let is_closed = self.is_closed();
        let items = self.project_items.ok_or_else(not_said)?;
        let is_whole = items.nodes.len() >= items.total_count;
        let is_whole = is_whole && items.nodes.iter().all(Option::is_some);
        let mut all = items.nodes.into_iter().enumerate();
        let ours = all.find_map(|(at, item)| {
            let item = item.filter(|item| item.project.id == field.project)?;
            Some((at, item))
        });
        let Some((at, item)) = ours else {
            return Err(if is_whole {
                gone(&change.key)
            } else {
                not_said()
            });
        };
        let path = format!("node.projectItems.nodes.{at}.choice");
        if let Some(why) = refused(missing, &path) {
            return Err(why);
        }
        let chosen = value::<project::Chosen>(item.choice).map_err(|_| not_said())?;
        let chosen = match chosen {
            Some(chosen) => chosen.choice(&field.choices).map_err(|_| not_said())?,
            None => None,
        };
        let now = chosen.map_or_else(|| without.clone(), |choice| choice.shown());
        let choices: Vec<_> = field.choices.iter().map(Choice::shown).collect();
        let mut wanted = change.to.iter();
        let to = wanted.find_map(|id| choices.iter().find(|choice| choice.id == *id));
        let is_back = change.to.iter().any(|id| status::is_same(id, &without.id));
        let (choice, to) = match to {
            Some(to) => (Some(to.id.clone()), to.clone()),
            None if is_back => (None, without),
            None => {
                let is_open = status::open_ones();
                let lands_elsewhere = is_closed && change.to.iter().any(|id| is_open.contains(id));
                let why = if lands_elsewhere {
                    CLOSED
                } else {
                    UNKNOWN_CHOICE
                };
                let way = Err(Failed::Refused(why.into()));
                return Ok(Plan { now, way });
            }
        };
        let way = Way::Choice {
            project: field.project.clone(),
            item: item.id,
            field: field.id.clone(),
            choice,
            to,
        };
        Ok(Plan { now, way: Ok(way) })
    }

    fn by_itself(self, missing: Option<&Missing>, to: &[StatusId]) -> Result<Plan, Failed> {
        for path in ["node.status", "node.repository.planningStatuses"] {
            if let Some(why) = refused(missing, path) {
                return Err(why);
            }
        }
        let statuses = self.repository.planning_statuses.as_ref();
        let without = statuses.map_or(Without::Preview, |_| Without::Status);
        let now = status::of(self.status.as_ref(), without, &self.state, self.reason());
        let statuses = statuses.iter().flat_map(|all| &all.nodes).flatten();
        let statuses: Vec<_> = statuses.collect();
        let way = self.way(&statuses, without, to);
        let way = way.map_err(Failed::Refused);
        Ok(Plan { now, way })
    }

    fn reason(&self) -> Option<&str> {
        self.state_reason.as_deref()
    }

    /// The first status of the column that the repo has. A column can also have those of
    /// other repos.
    fn way(&self, all: &[&Planning], without: Without, to: &[StatusId]) -> Result<Way, String> {
        let find = |id: &StatusId| all.iter().find(|status| status.shown().id == *id);
        let mut known = to.iter().filter_map(find);
        if let Some(status) = known.clone().find(|status| !status.is_duplicate()) {
            return Ok(Way::Status(status.shown().id.0));
        }
        if let Some(reason) = status::reason_of(to) {
            return Ok(Way::Close { reason, without });
        }
        if known.next().is_some() || to.contains(&status::duplicate()) {
            return Err(DUPLICATE.into());
        }
        if status::open_ones().iter().any(|id| to.contains(id)) {
            // With statuses, one that is open again gets one of them.
            return if all.is_empty() {
                Ok(Way::Reopen { without })
            } else {
                Err(STAYS.into())
            };
        }
        let repo = crate::clean::clean(&self.repository.name_with_owner);
        Err(format!(
            "{repo} has no status for this column. Move the issue to another one."
        ))
    }
}

fn gone(key: &StoryKey) -> Failed {
    let why = format!("{key} isn't in the Project any more, so it wasn't moved. Sync to see that.");
    Failed::Refused(why)
}

impl Way {
    fn request(&self, issue: &str) -> (&'static str, Value) {
        match self {
            Self::Status(status) => (SET_STATUS, json!({"issue": issue, "status": status})),
            Self::Close { reason, .. } => (CLOSE, json!({"issue": issue, "reason": reason})),
            Self::Reopen { .. } => (REOPEN, json!({"issue": issue})),
            Self::Choice {
                project,
                item,
                field,
                choice,
                ..
            } => {
                let mut variables = json!({"project": project, "item": item, "field": field});
                let Some(choice) = choice else {
                    return (CLEAR, variables);
                };
                variables["choice"] = choice.0.clone().into();
                (CHOOSE, variables)
            }
        }
    }

    /// Where the issue is by the answer of GitHub. One that says nothing about it leaves
    /// open whether the change was made.
    fn end(self, mut made: Value) -> Result<Status, Failed> {
        let without = match &self {
            Self::Choice { to, .. } => {
                let is_made = made["projectV2Item"]["id"].is_string();
                return is_made.then(|| to.clone()).ok_or_else(unreadable);
            }
            Self::Status(_) => Without::Status,
            Self::Close { without, .. } | Self::Reopen { without } => *without,
        };
        let issue = serde_json::from_value(made["issue"].take());
        let issue: Changed = issue.map_err(|_| unreadable())?;
        if matches!(self, Self::Status(_)) && issue.status.is_none() {
            return Err(unreadable());
        }
        let reason = issue.state_reason.as_deref();
        Ok(status::of(
            issue.status.as_ref(),
            without,
            &issue.state,
            reason,
        ))
    }
}

#[cfg(test)]
mod tests;
