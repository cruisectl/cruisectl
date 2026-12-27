//! Slides about the finished stories of a sprint, for its demo.
//!
//! [`suggest`] says which stories are worth a slide. The user chooses, and [`deck`] puts the
//! slides together. Only a story that is surely done gets one.

use serde::{Deserialize, Serialize};

use super::PrId;
use super::report::{Missing, StoryLine, Unread};

mod deck;
mod markdown;
mod pick;
#[cfg(test)]
mod tests;

pub use deck::{Deck, Slide, deck};
pub use markdown::Agents;
pub use pick::{Pick, Reason, Suggestion, suggest};

/// What the slides can be about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Material {
    /// The name of the sprint or of the time.
    pub title: String,
    pub goal: Option<String>,
    /// By rank.
    pub stories: Vec<Candidate>,
    pub unread: Vec<Unread>,
}

impl Material {
    fn lacks_stories(&self) -> bool {
        lacks_stories(&self.unread)
    }
}

/// Whether there can be stories that nobody knows of.
fn lacks_stories(unread: &[Unread]) -> bool {
    unread.iter().any(|unread| unread.what == Missing::Stories)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candidate {
    pub story: StoryLine,
    /// The name of its type in Jira.
    pub kind: String,
    pub points: Option<f32>,
    pub criteria: Vec<String>,
    /// The title of its epic.
    pub epic: Option<String>,
    pub prs: Vec<PrLine>,
    /// Whether an agent worked on it.
    pub by_agent: bool,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Done,
    Open,
    /// Nobody could read it. Such a story is never shown as done.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrLine {
    pub pr: PrId,
    pub link: Option<String>,
}
