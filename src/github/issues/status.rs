//! In which status an issue is, and which columns that makes.
//!
//! GitHub's own statuses are a preview, which some repos don't have and which can still
//! change. Without them, an issue is only open or closed.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::clean::clean;
use crate::domain::{BoardKind, Column, Limits, Status, StatusId};
use crate::github::answer::GitHubAnswer;
use crate::github::error::Failed;
use crate::github::reader::Reader;

/// The fields of a status.
macro_rules! status {
    () => {
        "status { id name category { key state } }"
    };
}
pub(super) use status;

/// A question with the preview, and the same without it. GitHub refuses a whole
/// question if it doesn't know a field in it.
macro_rules! with_and_without_preview {
    ($question:ident) => {
        [
            $question!(
                "planningStatuses(first: 100) { nodes { id name category { key state } } }",
                $crate::github::issues::status::status!()
            ),
            $question!("", ""),
        ]
    };
}
pub(super) use with_and_without_preview;

/// Keys of categories. GitHub may add others, so only the known ones mean something.
const BACKLOG: &str = "backlog";
const COMPLETED: &str = "completed";

/// Our own IDs, for what has no status at GitHub. None of GitHub's looks like them.
const OPEN: &str = "open";
const NONE: &str = "no-status";
const UNREAD: &str = "unread";
const CLOSED: &str = "closed";
const NOT_PLANNED: &str = "not-planned";
const DUPLICATE: &str = "duplicate";

/// What is on the board of a Project has IDs of its own. So a move that was meant for the
/// Project never changes the issue itself, also if the Project can't be read any more.
const ON_PROJECT: &str = "project:";

/// Whether GitHub knows the fields of the preview.
#[derive(Debug, Default)]
pub(super) struct Preview {
    is_unknown: AtomicBool,
}

impl Preview {
    pub fn look_again(&self) {
        self.is_unknown.store(false, Ordering::Relaxed);
    }

    /// Asks with the preview, or without it if GitHub doesn't know it.
    pub async fn ask<T: DeserializeOwned + Send + 'static>(
        &self,
        on: &Reader,
        [with, without]: [&'static str; 2],
        variables: Value,
    ) -> Result<GitHubAnswer<T>, Failed> {
        if !self.is_unknown.load(Ordering::Relaxed) {
            match on.ask(with, variables.clone()).await {
                Err(Failed::Refused(why)) if is_unknown_field(&why) => {}
                answer => return answer,
            }
        }
        let answer = on.ask(without, variables).await?;
        self.is_unknown.store(true, Ordering::Relaxed);
        Ok(answer)
    }
}

/// GitHub's words for a field that it doesn't have.
fn is_unknown_field(why: &str) -> bool {
    why.contains("doesn't exist on type")
}

/// A status of GitHub's own.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct Planning {
    id: String,
    name: String,
    /// GitHub always gives it so far.
    category: Option<Category>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct Category {
    key: String,
    state: String,
}

impl Planning {
    pub fn is(&self, other: &Self) -> bool {
        self.id == other.id
    }

    fn key(&self) -> &str {
        self.category.as_ref().map_or("", |category| &category.key)
    }

    fn is_closed(&self) -> bool {
        let category = self.category.as_ref();
        category.is_some_and(|category| category.state == "CLOSED")
    }

    /// GitHub takes it only together with the issue that this one repeats.
    pub fn is_duplicate(&self) -> bool {
        self.key() == "duplicate"
    }

    fn is_in_backlog(&self) -> bool {
        matches!(self.key(), BACKLOG | "draft")
    }

    pub fn shown(&self) -> Status {
        Status {
            id: StatusId(self.id.clone()),
            name: clean(&self.name),
        }
    }
}

/// What a repo or an issue has instead of a status of GitHub's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Without {
    /// GitHub has no statuses for this repo.
    Preview,
    /// Nobody has given it one.
    Status,
    /// GitHub didn't give it.
    Answer,
}

/// The status to show. A closed issue without one counts by the reason for that, as on
/// GitHub.
pub(super) fn of(
    own: Option<&Planning>,
    without: Without,
    state: &str,
    reason: Option<&str>,
) -> Status {
    if let Some(own) = own {
        return own.shown();
    }
    let (id, name) = match (state, reason, without) {
        ("CLOSED", Some("NOT_PLANNED"), _) => (NOT_PLANNED, "Not planned"),
        ("CLOSED", Some("DUPLICATE"), _) => (DUPLICATE, "Duplicate"),
        ("CLOSED", ..) => (CLOSED, "Closed"),
        ("OPEN", _, Without::Preview) => (OPEN, "Open"),
        ("OPEN", _, Without::Status) => (NONE, "No status"),
        _ => (UNREAD, "Unknown"),
    };
    Status {
        id: StatusId(id.into()),
        name: name.into(),
    }
}

/// The columns for all these statuses, from left to right. `None` stands for repos without
/// the preview.
pub(super) fn board(statuses: Option<&[Planning]>) -> (BoardKind, Vec<Column>) {
    let (open, closed) = (open_ones(), closed_ones());
    let Some(statuses) = statuses else {
        let columns = [("Open", open), ("Closed", closed)];
        let columns = columns.map(|(name, ids)| column(name, ids.into()));
        return (BoardKind::Columns, columns.into());
    };
    let of_key = |key: &str| statuses.iter().find(|status| status.key() == key);
    let name = |key: &str, usual: &str| of_key(key).map_or(usual.into(), |it| clean(&it.name));
    let (done, rest): (Vec<_>, Vec<_>) = statuses.iter().partition(|status| status.is_closed());
    let (backlog, rest): (Vec<_>, Vec<_>) = rest.into_iter().partition(|it| it.is_in_backlog());
    // Whatever goes to this column gets its first status.
    let (completed, other): (Vec<_>, Vec<_>) = done
        .into_iter()
        .partition(|status| status.key() == COMPLETED);
    let ids = |of: &[&Planning]| -> Vec<_> { of.iter().map(|it| it.shown().id).collect() };
    let mut columns = vec![column(
        &name(BACKLOG, "Backlog"),
        [ids(&backlog), open.into()].concat(),
    )];
    let first = columns.len();
    for status in rest {
        let Status { id, name } = status.shown();
        // Each owner has statuses of their own.
        let same = |column: &&mut Column| column.name.to_lowercase() == name.to_lowercase();
        match columns[first..].iter_mut().find(same) {
            Some(column) => column.statuses.push(id),
            None => columns.push(column(&name, vec![id])),
        }
    }
    columns.push(column(
        &name(COMPLETED, "Done"),
        [ids(&completed), ids(&other), closed.into()].concat(),
    ));
    (BoardKind::BacklogColumn, columns)
}

/// What an open issue can have instead of a status.
pub(super) fn open_ones() -> [StatusId; 3] {
    [NONE, OPEN, UNREAD].map(own_id)
}

/// The same for a closed one.
pub(super) fn closed_ones() -> [StatusId; 3] {
    [CLOSED, NOT_PLANNED, DUPLICATE].map(own_id)
}

/// Whether they stand for the same. An open issue without a status has one of two names,
/// and other issues of the board decide which.
pub(super) fn is_same(one: &StatusId, other: &StatusId) -> bool {
    let open = [NONE, OPEN].map(own_id);
    one == other || (open.contains(one) && open.contains(other))
}

/// The ID of the same on the board of a Project.
pub(super) fn on_project(id: &StatusId) -> StatusId {
    StatusId(format!("{ON_PROJECT}{}", id.0))
}

pub(super) fn is_on_project(id: &StatusId) -> bool {
    id.0.starts_with(ON_PROJECT)
}

pub(super) fn duplicate() -> StatusId {
    own_id(DUPLICATE)
}

/// How GitHub calls the reason to close an issue that goes to one of these. `None` if none
/// of them stands for that.
pub(super) fn reason_of(to: &[StatusId]) -> Option<&'static str> {
    let reasons = [(CLOSED, "COMPLETED"), (NOT_PLANNED, "NOT_PLANNED")];
    let mut reasons = reasons.into_iter();
    let found = reasons.find(|(id, _)| to.contains(&own_id(id)));
    found.map(|(_, reason)| reason)
}

fn own_id(id: &str) -> StatusId {
    StatusId(id.into())
}

pub(super) fn column(name: &str, statuses: Vec<StatusId>) -> Column {
    Column {
        name: name.into(),
        statuses,
        limits: Limits::default(),
    }
}

#[cfg(test)]
mod tests;
