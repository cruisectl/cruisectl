//! What is known of a story whose answer got lost, and what became of it.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde_json::Value;
use uuid::Uuid;

use crate::domain::Created;

/// One of ours that may be there. All but the tries is for a service that keeps no marks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostStory {
    /// The key of the project, or a repo such as `shop/pay`.
    pub project: String,
    /// Each time that it was sent, the last one at the end.
    pub tries: Vec<LostTry>,
    pub kind: String,
    /// As it was sent, like the text.
    pub title: String,
    /// Markdown.
    pub text: String,
    /// See [`NewStory::fields`](crate::domain::NewStory::fields).
    pub fields: BTreeMap<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LostTry {
    pub mark: Uuid,
    pub at: Timestamp,
}

impl LostStory {
    pub fn marks(&self) -> Vec<Uuid> {
        self.tries.iter().map(|one| one.mark).collect()
    }

    /// When it was sent first. `None` if it never was.
    pub fn since(&self) -> Option<Timestamp> {
        self.tries.iter().map(|one| one.at).min()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LostStoryFate {
    /// With the mark of the try that made it.
    There(Uuid, Created),
    /// Something is there that can be it, or it can't be read whether it is there. Only the
    /// user can tell. This says why, in whole sentences.
    Unsure(String),
    NotThere,
}

impl From<Option<(Uuid, Created)>> for LostStoryFate {
    fn from(found: Option<(Uuid, Created)>) -> Self {
        found.map_or(Self::NotThere, |(mark, created)| Self::There(mark, created))
    }
}
