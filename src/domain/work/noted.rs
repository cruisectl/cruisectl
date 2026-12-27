//! The user's own notes on lines of a change, for the agent that has written it. They never
//! get to GitHub.

use serde::{Deserialize, Serialize};

use super::turn::Turn;
use super::user::with_order;
use super::{Next, Open, Work};
use crate::clean::clean;
use crate::domain::{LineRemark, Sha};

/// A note as the user saw it when they sent it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Noted {
    pub note: LineRemark,
    /// The commit in which its lines have their numbers. `None` if nobody knows it any more.
    pub commit: Option<Sha>,
    /// The code has changed since, and nobody knows for sure where its lines are now.
    #[serde(default)]
    pub may_not_fit: bool,
}

/// Why an agent can't get these notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotNoted {
    /// Something runs, the work is over, the user has its folder, or it has no pull request.
    NotNow,
    TooMany,
    TooLong,
}

/// So many can be open for an agent at once.
pub const MOST_NOTED: usize = 30;
/// In characters, of all that are open. With more, an agent loses sight of the first ones.
pub const LONGEST_NOTED: usize = 40_000;

impl Work {
    fn open_notes(&self) -> impl Iterator<Item = &Noted> {
        self.open.iter().filter_map(|open| match open {
            Open::Noted { note, .. } => Some(note),
            _ => None,
        })
    }

    /// Those that its agent doesn't have yet.
    pub fn new_notes(&self, notes: Vec<Noted>) -> Vec<Noted> {
        let mut notes = notes;
        notes.retain(|new| !self.open_notes().any(|old| old.note.is_same(&new.note)));
        notes
    }

    /// Why the agent of this work can't get these notes too.
    pub fn why_not_noted(&self, notes: &[Noted]) -> Option<NotNoted> {
        let all = || self.open_notes().chain(notes);
        let letters = |one: &Noted| one.note.body.chars().count();
        if self.pr.is_none() || self.pushed.is_none() || !self.takes_orders() {
            Some(NotNoted::NotNow)
        } else if all().count() > MOST_NOTED {
            Some(NotNoted::TooMany)
        } else if all().map(letters).sum::<usize>() > LONGEST_NOTED {
            Some(NotNoted::TooLong)
        } else {
            None
        }
    }
}

impl Turn<'_> {
    /// `text` can be blank if there are notes.
    pub(super) fn send_notes(self, work: Work, text: &str, notes: &[Noted]) -> Next {
        let notes = work.new_notes(notes.to_vec());
        let has_text = !clean(text).trim().is_empty();
        let has_nothing = !has_text && notes.is_empty();
        if has_nothing || work.why_not_noted(&notes).is_some() {
            return Next::rest(work);
        }
        self.begin_with(work, |mut work| {
            if has_text {
                let text = text.to_owned();
                work = with_order(work, |id| Open::Wish { id, text });
            }
            notes.into_iter().fold(work, |work, note| {
                with_order(work, |id| Open::Noted { id, note })
            })
        })
    }
}
