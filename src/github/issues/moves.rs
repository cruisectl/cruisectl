//! Moves an issue to another column.
//!
//! What a column stands for depends on the board: a choice in the Project, a status of
//! GitHub's own, or only open and closed. The IDs tell which board the user saw, and only
//! what that board shows is changed. GitHub has no way to say "only if it's still where I
//! read it", so that is read right before the change.

pub(super) mod ways;

use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep_until};

use super::list::{Nodes, key};
use super::look::about;
use super::project::{self, Project, StatusField, value};
use super::status::{self, Planning, Preview, Without, with_and_without_preview};
use super::talk::{FRESH, READ};
use super::{refused, why};
use crate::domain::{Status, StatusId, StoryKey};
use crate::github::answer::Missing;
use crate::github::cloud::of_change;
use crate::github::error::{Failed, unreadable};
use crate::github::reader::{Hands, Reader};
use crate::ports::{CHANGE_LIMIT, IssueClosed, PortError, StatusMove, StoryMoved};

const CLOSED_STATE: &str = "CLOSED";
const NO_FIELD: &str = "The Project has no field \"Status\" for its columns any more.";
const NO_PROJECT: &str = "This board is from a Project that isn't in your settings.";
/// After the reason why nobody can move a card of the Project.
const LEFT_ALONE: &str = "So the issue wasn't moved.";
const SYNC: &str = "Sync to see what the board can show now.";
const UNKNOWN_CHOICE: &str = "The Project doesn't have this column any more. Sync to see its \
                              columns.";
const CLOSED: &str = "This issue is closed, so without a status it would count as done. Reopen it \
                      on GitHub first.";
const STAYS: &str = "GitHub can't take the status away from an issue again. Move it to another \
                     column.";
const STAYS_CLOSED: &str = "GitHub can't take the status away from an issue again. To open it \
                            again, move it to a column for open issues.";
const DUPLICATE: &str = "GitHub wants to know which issue it repeats. Close it as a duplicate on \
                         GitHub.";

macro_rules! place {
    ($of_repo:expr, $of_issue:expr) => {
        concat!(
            "query WhereIs($id: ID!) {
  node(id: $id) { ...on Issue {
    number state stateReason
    ",
            $of_issue,
            "
    repository { nameWithOwner ",
            $of_repo,
            " }
  } }
}"
        )
    };
}

const PLACE: [&str; 2] = with_and_without_preview!(place);

/// Apart from the other, since a login without a right for Projects may not even name them.
const PLACE_ON_PROJECT: &str = "query WhereOnProject($id: ID!, $field: String!) {
  node(id: $id) { ...on Issue {
    number state stateReason
    repository { nameWithOwner }
    projectItems(first: 100, includeArchived: false) {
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
}";

const SET_STATUS: &str = concat!(
    "mutation SetStatus($issue: ID!, $status: ID!) {
  made: setIssueStatus(input: {issueId: $issue, statusId: $status}) {
    issue { state stateReason ",
    status::status!(),
    " }
  }
}"
);

macro_rules! close {
    ($of_issue:expr) => {
        concat!(
            "mutation Close($issue: ID!, $reason: IssueClosedStateReason!) {
  made: closeIssue(input: {issueId: $issue, stateReason: $reason}) {
    issue { state stateReason ",
            $of_issue,
            " }
  }
}"
        )
    };
}

const CLOSE: &str = close!("");
/// GitHub gives the issue the status that fits the reason.
const CLOSE_WITH_STATUS: &str = close!(status::status!());
const REOPEN: &str = "mutation Reopen($issue: ID!) {
  made: reopenIssue(input: {issueId: $issue}) { issue { state stateReason } }
}";
const CHOOSE: &str = "mutation Choose(
  $project: ID!, $item: ID!, $field: ID!, $choice: String!
) {
  made: updateProjectV2ItemFieldValue(input: {
    projectId: $project, itemId: $item, fieldId: $field, value: {singleSelectOptionId: $choice}
  }) { projectV2Item { id content { ...on Issue { state } } } }
}";
const CLEAR: &str = "mutation Clear($project: ID!, $item: ID!, $field: ID!) {
  made: clearProjectV2ItemFieldValue(input: {
    projectId: $project, itemId: $item, fieldId: $field
  }) { projectV2Item { id content { ...on Issue { state } } } }
}";
/// For a Project that shares its statuses with the issues.
const STATE_AFTER: &str = "query StateAfter($id: ID!) { node(id: $id) { ...on Issue { state } } }";
/// GitHub may open the issue only after it has answered that the card moved.
const PAUSE: Duration = Duration::from_secs(1);
/// So long after the start, nobody looks any more. The engine waits for 20 seconds.
const LOOK_AFTER: Duration = Duration::from_secs(17);
const _: () = assert!(LOOK_AFTER.as_secs() < CHANGE_LIMIT.as_secs());

/// What the issue is read for.
#[derive(Clone, Copy)]
pub(super) enum Aim {
    /// A move, so whatever ends it has to say that the issue wasn't moved.
    Move,
    /// A form that only asks where it could go.
    Look,
}

impl Aim {
    fn ends(self, reason: &str, next: &str) -> Failed {
        Failed::Refused(match self {
            Self::Move => format!("{reason}, so it wasn't moved. {next}"),
            Self::Look => format!("{reason}. {next}"),
        })
    }

    pub fn not_said(self) -> Failed {
        let why = "GitHub didn't say where this issue is now";
        Failed::NoAnswer(match self {
            Self::Move => format!("{why}, so it wasn't moved."),
            Self::Look => format!("{why}. Try again."),
        })
    }
}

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
    /// Only if a Project makes the board.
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
    is_closed: bool,
    way: Result<Way, PortError>,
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
        choice: Option<String>,
        to: Status,
    },
}

/// Moves the issue if it is still where the user saw it, and says where it is then and
/// whether it is closed.
pub(super) async fn make(
    hands: &Hands<'_>,
    preview: &Preview,
    project: Option<&str>,
    change: &StatusMove,
) -> Result<StoryMoved, PortError> {
    let start = Instant::now();
    let on = hands.reader().until(start + READ);
    let not_sent = |failed: Failed| of_change(failed.before_change());
    let field = if change.expected.is_on_project() {
        let field = field_of(&on, preview, project).await;
        Some(field.map_err(not_sent)?)
    } else {
        None
    };
    let plan = plan(&on, preview, field.as_ref(), change).await;
    let latest = Instant::now() + FRESH;
    let Plan {
        now,
        is_closed,
        way,
    } = plan.map_err(not_sent)?;
    if !status::is_same(&now.id, &change.expected) {
        return Err(PortError::Changed { now: now.name });
    }
    if change.to.iter().any(|id| status::is_same(id, &now.id)) {
        return Ok(StoryMoved {
            status: now,
            closed: closed_if(is_closed),
        });
    }
    let way = way?;
    let (mutation, variables) = way.request(&change.id.0);
    let sent = hands.change_until(latest, mutation, variables).await;
    let sent = sent.map_err(|error| of_change(project::to_change(error)))?;
    let (mut data, missing) = sent.split();
    let moved = way.end(data["made"].take(), missing.as_ref(), is_closed);
    let mut moved = moved.map_err(of_change)?;
    if moved.closed == IssueClosed::Perhaps {
        let on = hands.reader().until(start + LOOK_AFTER);
        moved.closed = look_after(&on, &change.id.0, start + LOOK_AFTER).await;
    }
    Ok(moved)
}

/// Whether the issue is still closed after its card has moved. The move itself has worked, so
/// nothing that goes wrong here is an error.
async fn look_after(on: &Reader, issue: &str, end: Instant) -> IssueClosed {
    let at = Instant::now() + PAUSE;
    if at >= end {
        return IssueClosed::Perhaps;
    }
    sleep_until(at).await;
    let asked = on.ask::<Value>(STATE_AFTER, json!({"id": issue})).await;
    let answer = asked.map(|asked| asked.split().0);
    match answer
        .as_ref()
        .map(|answer| answer["node"]["state"].as_str())
    {
        Ok(Some(CLOSED_STATE)) => IssueClosed::Yes,
        Ok(Some("OPEN")) => IssueClosed::No,
        _ => IssueClosed::Perhaps,
    }
}

fn closed_if(is_closed: bool) -> IssueClosed {
    if is_closed {
        IssueClosed::Yes
    } else {
        IssueClosed::No
    }
}

/// The field that makes the columns of the Project. The board can still show a Project that
/// nobody can read any more. Then nothing may move, least of all the issue itself.
async fn field_of(
    on: &Reader,
    preview: &Preview,
    name: Option<&str>,
) -> Result<StatusField, Failed> {
    let lost = |why: &str| Failed::Refused(format!("{why} {LEFT_ALONE} {SYNC}"));
    let Some(name) = name else {
        return Err(lost(NO_PROJECT));
    };
    let project = Project { on, preview, name };
    match project.status_field().await {
        Ok(field) => field.ok_or_else(|| lost(NO_FIELD)),
        Err(error) => Err(unreadable_project(name, error, Aim::Move)),
    }
}

/// Why nothing on the Project can be changed, if it's the login that can't read it.
pub(super) fn unreadable_project(name: &str, error: Failed, aim: Aim) -> Failed {
    if !error.is_closed_to_us() {
        return error;
    }
    let why = about(&format!("The Project {name} can't be read"), &error);
    Failed::Refused(match aim {
        Aim::Move => format!("{why} {LEFT_ALONE} {SYNC}"),
        Aim::Look => format!("{why} {SYNC}"),
    })
}

async fn plan(
    on: &Reader,
    preview: &Preview,
    field: Option<&StatusField>,
    change: &StatusMove,
) -> Result<Plan, Failed> {
    let (now, missing) = look(on, preview, field, &change.id.0).await?;
    let missing = missing.as_ref();
    is_still(&change.key, &now.key(), Aim::Move)?;
    match field {
        Some(field) => now.on_project(field, missing, change),
        None => now.by_itself(missing, &change.to),
    }
}

/// Reads where the issue is.
async fn look(
    on: &Reader,
    preview: &Preview,
    field: Option<&StatusField>,
    id: &str,
) -> Result<(Now, Option<Missing>), Failed> {
    let asked = match field {
        Some(field) => {
            let variables = json!({"id": id, "field": field.name});
            on.ask::<Answer>(PLACE_ON_PROJECT, variables).await?
        }
        None => preview.ask(on, PLACE, json!({"id": id})).await?,
    };
    let (answer, missing) = asked.split();
    let gone = || why(missing.as_ref(), "node").unwrap_or(Failed::NotFound);
    let now = answer.node.ok_or_else(gone)?;
    Ok((now, missing))
}

/// The issue on the Project that makes the board.
struct Card {
    item: String,
    now: Status,
    /// Where it is without a choice.
    without: Status,
}

impl Now {
    fn is_closed(&self) -> bool {
        self.state == CLOSED_STATE
    }

    fn key(&self) -> StoryKey {
        key(&self.repository.name_with_owner, self.number)
    }

    fn card(
        self,
        field: &StatusField,
        missing: Option<&Missing>,
        (key, aim): (&StoryKey, Aim),
    ) -> Result<Card, Failed> {
        let not_said = || aim.not_said();
        let mut without = status::of(None, Without::Status, &self.state, self.reason());
        without.id = without.id.on_project();
        let items = self.project_items.ok_or_else(not_said)?;
        let is_whole = items.nodes.len() >= items.total_count;
        let is_whole = is_whole && items.nodes.iter().all(Option::is_some);
        let mut all = items.nodes.into_iter().enumerate();
        let ours = all.find_map(|(at, item)| {
            let item = item.filter(|item| item.project.id == field.project)?;
            Some((at, item))
        });
        let Some((at, item)) = ours else {
            return Err(if is_whole { gone(key, aim) } else { not_said() });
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
        Ok(Card {
            item: item.id,
            now,
            without,
        })
    }

    /// The board shows only what the Project says.
    fn on_project(
        self,
        field: &StatusField,
        missing: Option<&Missing>,
        change: &StatusMove,
    ) -> Result<Plan, Failed> {
        let is_closed = self.is_closed();
        let Card { item, now, without } = self.card(field, missing, (&change.key, Aim::Move))?;
        let find = |id: &StatusId| field.choices.iter().find(|choice| choice.shown().id == *id);
        let is_back = change.to.iter().any(|id| status::is_same(id, &without.id));
        let (choice, to) = match change.to.iter().find_map(find) {
            Some(choice) => (Some(choice.id().to_string()), choice.shown()),
            None if is_back => (None, without),
            None => {
                let open = status::open_ones().map(|id| id.on_project());
                let is_for_open = change.to.iter().any(|id| open.contains(id));
                let way = Err(if is_closed && is_for_open {
                    PortError::Refused(CLOSED.into())
                } else {
                    PortError::Never(UNKNOWN_CHOICE.into())
                });
                return Ok(Plan {
                    now,
                    is_closed,
                    way,
                });
            }
        };
        let way = Way::Choice {
            project: field.project.clone(),
            item,
            field: field.id.clone(),
            choice,
            to,
        };
        Ok(Plan {
            now,
            is_closed,
            way: Ok(way),
        })
    }

    /// The status of the issue itself.
    fn own(&self, missing: Option<&Missing>) -> Result<(Status, Without), Failed> {
        for path in ["node.status", "node.repository.planningStatuses"] {
            if let Some(why) = refused(missing, path) {
                return Err(why);
            }
        }
        let statuses = self.repository.planning_statuses.as_ref();
        let without = statuses.map_or(Without::Preview, |_| Without::Status);
        let now = status::of(self.status.as_ref(), without, &self.state, self.reason());
        Ok((now, without))
    }

    /// Whether the issue can have more than open and closed.
    fn has_statuses(&self) -> bool {
        let statuses = self.repository.planning_statuses.as_ref();
        statuses.is_some_and(|all| !all.nodes.is_empty())
    }

    /// All that the issue itself can have. `None` if GitHub left one out.
    fn own_statuses(&self) -> Option<Vec<Status>> {
        let statuses = self.repository.planning_statuses.as_ref();
        let without = statuses.map_or(Without::Preview, |_| Without::Status);
        let all = statuses.map_or(&[][..], |all| &all.nodes);
        if all.is_empty() {
            let own = ["OPEN", "CLOSED"].map(|state| status::of(None, without, state, None));
            return Some(own.into());
        }
        all.iter()
            .map(|it| it.as_ref().map(Planning::shown))
            .collect()
    }

    fn by_itself(self, missing: Option<&Missing>, to: &[StatusId]) -> Result<Plan, Failed> {
        let (now, without) = self.own(missing)?;
        let statuses = self.repository.planning_statuses.as_ref();
        let statuses = statuses.iter().flat_map(|all| &all.nodes).flatten();
        let statuses: Vec<_> = statuses.collect();
        let way = self.way(&statuses, without, to);
        let way = way.map_err(PortError::Never);
        let is_closed = self.is_closed();
        Ok(Plan {
            now,
            is_closed,
            way,
        })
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
                let why = if self.is_closed() {
                    STAYS_CLOSED
                } else {
                    STAYS
                };
                Err(why.into())
            };
        }
        let repo = crate::clean::clean(&self.repository.name_with_owner);
        Err(format!(
            "{repo} has no status for this column. Move the issue to another one."
        ))
    }
}

/// The ID of an issue goes on to work after somebody has given it to another repo.
pub(super) fn is_still(old: &StoryKey, now: &StoryKey, aim: Aim) -> Result<(), Failed> {
    if now.0.eq_ignore_ascii_case(&old.0) {
        return Ok(());
    }
    Err(aim.ends(&format!("{old} is {now} now"), "Sync to see it."))
}

pub(super) fn gone(key: &StoryKey, aim: Aim) -> Failed {
    let why = format!("{key} isn't in the Project any more");
    aim.ends(&why, "Sync to see that.")
}

impl Way {
    fn request(&self, issue: &str) -> (&'static str, Value) {
        match self {
            Self::Status(status) => (SET_STATUS, json!({"issue": issue, "status": status})),
            Self::Close { reason, without } => {
                let has_status = *without == Without::Status;
                let mutation = if has_status { CLOSE_WITH_STATUS } else { CLOSE };
                (mutation, json!({"issue": issue, "reason": reason}))
            }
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
                variables["choice"] = choice.clone().into();
                (CHOOSE, variables)
            }
        }
    }

    /// Where the issue is by the answer of GitHub. One that says nothing about it leaves
    /// open whether the change was made. A choice in a Project can open or close the issue
    /// too, but perhaps only a moment later. So one that `was_closed` needs another look.
    fn end(
        self,
        mut made: Value,
        missing: Option<&Missing>,
        was_closed: bool,
    ) -> Result<StoryMoved, Failed> {
        let without = match &self {
            Self::Choice { to, .. } => {
                let is_made = made["projectV2Item"]["id"].is_string();
                let closed = match made["projectV2Item"]["content"]["state"].as_str() {
                    Some("OPEN") => IssueClosed::No,
                    _ if was_closed => IssueClosed::Perhaps,
                    state => closed_if(state == Some(CLOSED_STATE)),
                };
                let moved = is_made.then(|| StoryMoved {
                    status: to.clone(),
                    closed,
                });
                return moved.ok_or_else(unreadable);
            }
            Self::Status(_) => Without::Status,
            Self::Close { without, .. } | Self::Reopen { without } => *without,
        };
        let issue = serde_json::from_value(made["issue"].take());
        let issue: Changed = issue.map_err(|_| unreadable())?;
        let is_unread =
            matches!(self, Self::Status(_)) || refused(missing, "made.issue.status").is_some();
        if issue.status.is_none() && is_unread {
            return Err(unreadable());
        }
        let reason = issue.state_reason.as_deref();
        let status = status::of(issue.status.as_ref(), without, &issue.state, reason);
        Ok(StoryMoved {
            status,
            closed: closed_if(issue.state == CLOSED_STATE),
        })
    }
}

#[cfg(test)]
pub(super) mod tests;
