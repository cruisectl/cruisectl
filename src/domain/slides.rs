//! Slides about the finished stories of a sprint, for its demo.
//!
//! [`suggest`] says which stories are worth a slide. The user chooses, and [`deck`] puts the
//! slides together. Only a story that is surely done gets one.

use serde::{Deserialize, Serialize};

use super::PrId;
use super::report::{Missing, StoryLine, Unread};

mod choice;
mod deck;
mod fillers;
mod markdown;
mod pick;
mod room;
#[cfg(test)]
mod tests;
mod text;

pub use choice::{SentSlides, SlideChoice};
pub use deck::{Deck, Slide, deck};
pub use markdown::AgentsOnSlides;
pub use pick::{Pick, SlideReason, Suggestion, suggest};
pub use text::{SlideText, SlidesByAi};

/// What the slides can be about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DemoMaterial {
    /// The name of the sprint or of the time.
    pub title: String,
    pub goal: Option<String>,
    /// By rank.
    pub stories: Vec<DemoStory>,
    pub unread: Vec<Unread>,
}

impl DemoMaterial {
    fn lacks_stories(&self) -> bool {
        lacks_stories(&self.unread)
    }
}

/// Whether there can be stories that nobody knows of.
fn lacks_stories(unread: &[Unread]) -> bool {
    unread.iter().any(|unread| unread.what == Missing::Stories)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DemoStory {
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
    pub state: StoryState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoryState {
    Done,
    Open,
    /// Nobody can say whether it was finished then, and [`DemoMaterial::unread`] says why. Such
    /// a story is never shown as done.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrLine {
    pub pr: PrId,
    pub link: Option<String>,
}
