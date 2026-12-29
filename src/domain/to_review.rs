//! What becomes of a story when its pull request goes to the team.

use serde::{Deserialize, Serialize};

use super::action::other_owner;
use super::quote::without_quotes;
use super::{
    Action, BoardKind, JiraAccount, Person, Pr, Snapshot, Status, StoryKey, StoryService, in_quotes,
};

const BY_ITSELF: &str = " GitHub may still move it by itself.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToReview {
    Goes(Box<ReviewTrip>),
    /// It waits for the team already.
    There {
        key: StoryKey,
        status: String,
    },
    /// It is an issue that can only be open or closed, so it can't wait anywhere.
    OnlyOpenOrClosed(StoryKey),
    /// Nobody can tell where it should go, or it can't go there.
    Stays {
        key: StoryKey,
        /// For the user.
        why: String,
    },
}

/// One move of one story, as the user saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewTrip {
    pub key: StoryKey,
    /// Another one can have a story with the same key.
    pub account: Option<JiraAccount>,
    pub from: Status,
    pub to: Status,
    /// Where the board shows it then, if it does.
    pub column: Option<String>,
}

impl ReviewTrip {
    pub fn action(&self) -> Action {
        Action::move_exactly(self.key.clone(), self.from.clone(), self.to.clone())
    }

    /// Whose story it is, if it's somebody else's.
    pub fn owner<'a>(&self, s: &'a Snapshot) -> Option<&'a Person> {
        let story = s.stories.iter().find(|story| story.key == self.key)?;
        other_owner(story, s)
    }

    /// Such as `from "Doing" to "Review"`. The column says where to look for it, unless it
    /// has the same name.
    fn way(&self) -> String {
        let (from, to) = (in_quotes(&self.from.name), in_quotes(&self.to.name));
        let column = self.column.as_ref().map(|column| in_quotes(column));
        let column = column.filter(|column| *column != to);
        let column = column.map(|column| format!(" in the column {column}"));
        format!("from {from} to {to}{}", column.unwrap_or_default())
    }
}

impl ToReview {
    pub fn key(&self) -> &StoryKey {
        match self {
            Self::Goes(trip) => &trip.key,
            Self::There { key, .. } | Self::Stays { key, .. } | Self::OnlyOpenOrClosed(key) => key,
        }
    }

    pub fn trip(&self) -> Option<&ReviewTrip> {
        match self {
            Self::Goes(trip) => Some(trip),
            Self::There { .. } | Self::Stays { .. } | Self::OnlyOpenOrClosed(_) => None,
        }
    }

    /// What the user reads before they decide.
    pub fn text(&self, s: &Snapshot) -> String {
        match self {
            Self::Goes(trip) => {
                let owner = trip.owner(s).map(|owner| without_quotes(&owner.name));
                let owner = owner.map(|owner| format!(" It is {owner}'s story."));
                let owner = owner.unwrap_or_default();
                format!("{} moves {}.{owner}", trip.key, trip.way())
            }
            Self::There { key, status } => format!("{key} is in {} already.", in_quotes(status)),
            Self::OnlyOpenOrClosed(key) => {
                format!("GitHub has no statuses for {key}, so it stays as it is.")
            }
            Self::Stays { key, why } => format!("About {key}: {why}{}", by_itself(key, s)),
        }
    }
}

/// What to add if a story isn't moved. Empty unless GitHub may do it.
pub fn by_itself(key: &StoryKey, s: &Snapshot) -> &'static str {
    if may_go_by_itself(key, s) {
        BY_ITSELF
    } else {
        ""
    }
}

/// Whether GitHub may give this issue another status. It does that once a draft that is linked
/// to the issue is ready, but not on a Project with columns of its own.
fn may_go_by_itself(key: &StoryKey, s: &Snapshot) -> bool {
    let mut shown = s.columns.iter().flat_map(|column| &column.statuses);
    let has_statuses = s.service == StoryService::GitHub
        && s.board != BoardKind::Columns
        && !shown.any(super::StatusId::is_on_project);
    let is_linked = |pr: &Pr| pr.story.as_ref() == Some(key) || pr.also.contains(key);
    let is_ready_soon = |pr: &Pr| pr.is_open() && pr.draft && is_linked(pr);
    has_statuses && s.prs.iter().any(is_ready_soon)
}

/// Says that these aren't moved, but only what is true if GitHub does it. All belong to the
/// same pull request. `None` without any.
pub fn left_alone(keys: &[&StoryKey], s: &Snapshot) -> Option<String> {
    let (last, rest) = keys.split_last()?;
    let rest: Vec<&str> = rest.iter().map(|key| &*key.0).collect();
    let (names, stay, are, them) = if rest.is_empty() {
        (last.0.clone(), "stays where it is", "it is", "it")
    } else {
        let names = format!("{} and {last}", rest.join(", "));
        (names, "stay where they are", "they are", "them")
    };
    Some(if may_go_by_itself(last, s) {
        format!("cruisectl leaves {names} where {are}. GitHub may move {them} by itself.")
    } else {
        format!("{names} {stay}.")
    })
}
