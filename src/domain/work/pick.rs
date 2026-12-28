//! The comments of people that the user gives to the agent. No agent gets one by itself.

use serde::{Deserialize, Serialize};

use super::turn::Turn;
use super::user::with_order;
use super::{Hold, Next, Open, Phase, Step, Work};
use crate::clean::{clean, clean_lines};
use crate::domain::{FilePlace, RemarkId};

/// A comment as the user has read it when they picked it. What its author changes afterwards
/// isn't what the user has said yes to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picked {
    pub remark: RemarkId,
    pub text: String,
    /// `None` if it is about the whole pull request.
    pub place: Option<FilePlace>,
    /// Whether the text goes on.
    #[serde(default)]
    pub is_cut: bool,
}

/// Why an agent can't get a comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPicked {
    Empty,
    /// The agent has it already and hasn't done it yet.
    Known,
    TooMany,
    /// The work is over, the user has its folder, or it has no pull request.
    NotNow,
}

/// So many at once are open for an agent. Each is a wish of its own.
pub const MOST_PICKED: usize = 10;
/// In characters. A longer one is hardly about one thing.
const LONGEST: usize = 4_000;

impl Picked {
    /// With words that are safe to show, and no more than an agent gets. The user has to
    /// see it like this before they say yes.
    #[must_use]
    pub fn tidy(self) -> Self {
        let text = clean_lines(&self.text);
        let cut = text.char_indices().nth(LONGEST);
        let cut = cut.map(|(end, _)| format!("{}…", &text[..end]));
        let place = self.place.map(|place| FilePlace {
            path: clean(&place.path),
            ..place
        });
        Self {
            is_cut: self.is_cut || cut.is_some(),
            text: cut.unwrap_or(text),
            place,
            ..self
        }
    }
}

impl Work {
    /// Why the agent of this work can't get this comment.
    pub fn why_not_picked(&self, comment: &Picked) -> Option<NotPicked> {
        let picked = self.open.iter().filter_map(|open| match open {
            Open::Picked { comment, .. } => Some(comment),
            _ => None,
        });
        let picked: Vec<&Picked> = picked.collect();
        // Somebody can have changed its text since.
        let is_same = |old: &&Picked| old.remark == comment.remark && old.text == comment.text;
        let is_theirs = self.hold == Some(Hold::TakenOver);
        if self.pr.is_none() || self.pushed.is_none() || self.phase.is_over() || is_theirs {
            Some(NotPicked::NotNow)
        } else if clean(&comment.text).trim().is_empty() {
            Some(NotPicked::Empty)
        } else if picked.iter().any(is_same) {
            Some(NotPicked::Known)
        } else if picked.len() >= MOST_PICKED {
            Some(NotPicked::TooMany)
        } else {
            None
        }
    }
}

impl Turn<'_> {
    pub(super) fn pick(self, work: Work, comment: &Picked) -> Next {
        if work.why_not_picked(comment).is_some() {
            return Next::rest(work);
        }
        let comment = comment.clone();
        let order = |id| Open::Picked { id, comment };
        if work.takes_orders() {
            return self.begin_with(work, |work| with_order(work, order));
        }
        // The step that runs doesn't know of it, so it stays open until the next fix. If that
        // step is a fix, it counts as the first of the new rounds.
        let round = u8::from(work.phase == Phase::Doing(Step::Fix));
        Next::rest(Work {
            round,
            ..with_order(work, order)
        })
    }
}
