//! What becomes of a story when its pull request goes to the team.

use serde::{Deserialize, Serialize};

use super::action::other_owner;
use super::quote::without_quotes;
use super::{Action, JiraAccount, Person, Snapshot, Status, StoryKey, in_quotes};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToReview {
    Goes(Box<ReviewTrip>),
    /// It waits for the team already.
    There {
        key: StoryKey,
        status: String,
    },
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
            Self::There { key, .. } | Self::Stays { key, .. } => key,
        }
    }

    pub fn trip(&self) -> Option<&ReviewTrip> {
        match self {
            Self::Goes(trip) => Some(trip),
            Self::There { .. } | Self::Stays { .. } => None,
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
            Self::Stays { key, why } => format!("About {key}: {why}"),
        }
    }
}
