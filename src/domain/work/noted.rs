//! The user's own notes on lines of a change, for the agent that has written it. They never
//! get to GitHub.

use serde::{Deserialize, Serialize};

use super::turn::Turn;
use super::user::{new_rounds, start_afresh, with_order};
use super::{Answer, Hold, Need, Next, Open, OrderId, Settled, Work};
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
    /// The agent has refused it, and the user still wants it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_wanted: bool,
}

/// A note that the agent did nothing about. It isn't open any more, but only the user can
/// settle it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedNote {
    pub id: OrderId,
    pub note: Noted,
    /// What the agent says about it. `None` if it says nothing.
    pub reason: Option<String>,
}

impl RefusedNote {
    pub fn point(&self) -> Open {
        Open::Noted {
            id: self.id,
            note: self.note.clone(),
        }
    }
}

/// Why an agent can't get these notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotNoted {
    /// Something runs, the work is over, the user has its folder, or nothing is built yet.
    NotNow,
    TooMany,
    TooLong,
}

/// So many can be open for an agent at once.
pub const MOST_NOTED: usize = 30;
/// In characters, of all that are open. With more, an agent loses sight of the first ones.
pub const LONGEST_NOTED: usize = 40_000;

/// So many of a work are shown, the newest ones. Nobody reads more, and a work can go on for
/// weeks.
pub const MOST_SEEN_NOTES: usize = 30;

impl Noted {
    /// With its place, for whoever has nothing else of it any more.
    pub fn in_words(&self) -> String {
        let doubt = self.doubt();
        format!("{}{doubt}: {}", self.note.place(), self.note.body)
    }

    /// Stands behind the place. Empty if there is none.
    pub fn doubt(&self) -> &'static str {
        match (self.may_not_fit, &self.commit) {
            (false, _) => "",
            // Nobody has looked where the lines are by now.
            (true, Some(_)) => " (the code may have changed)",
            (true, None) => " (the code has changed)",
        }
    }
}

fn notes_in(points: &[Open]) -> impl Iterator<Item = &Noted> {
    points.iter().filter_map(|open| match open {
        Open::Noted { note, .. } => Some(note),
        _ => None,
    })
}

impl Work {
    /// Those that its agent doesn't have yet. What it has done counts until it is on GitHub,
    /// since it comes back if that fails.
    pub fn new_notes(&self, notes: Vec<Noted>) -> Vec<Noted> {
        let is_known = |new: &Noted| {
            let refused = self.refused_notes.iter().map(|refused| &refused.note);
            let known = notes_in(&self.open).chain(notes_in(&self.carried_out));
            let mut known = known.chain(refused);
            known.any(|old| old.note.is_same(&new.note))
        };
        let mut notes = notes;
        notes.retain(|new| !is_known(new));
        notes
    }

    /// Whether the note is about another commit than the one on GitHub, although the user saw
    /// no doubt: their page can be behind. Before the first push it is about the files as they
    /// are, and nothing changes them while the work waits.
    pub fn is_ahead_of(&self, one: &Noted) -> bool {
        let commit = one.commit.as_ref().and_then(Sha::commit);
        !one.may_not_fit && commit != self.pushed.as_ref()
    }

    /// The work after an agent came to its end that was told of these points. A note that it
    /// says nothing about is as good as refused: nobody knows whether anything was done.
    pub(super) fn with_refused_notes(self, told: &[Open], answers: &[Answer]) -> Self {
        let said = |point: &Open| {
            let mut answers = answers.iter().filter(|answer| answer.point == *point);
            answers.next().map(|answer| &answer.how)
        };
        let refused = self.open.iter().filter_map(|point| {
            let Open::Noted { id, note } = point else {
                return None;
            };
            let reason = match said(point) {
                _ if !told.contains(point) => return None,
                Some(Settled::Fixed | Settled::Changed(_)) => return None,
                Some(Settled::Rejected(reason)) => Some(reason),
                None => None,
            };
            let reason = reason.filter(|reason| !clean(reason).trim().is_empty());
            Some(RefusedNote {
                id: *id,
                note: note.clone(),
                reason: reason.cloned(),
            })
        });
        let refused: Vec<RefusedNote> = refused.collect();
        let is_refused = |id: OrderId| refused.iter().any(|one| one.id == id);
        let mut work = self;
        work.open
            .retain(|point| !point.order().is_some_and(is_refused));
        // If the user still wants it, somebody has to begin with it anew.
        work.begun.retain(|id| !is_refused(*id));
        work.refused_notes.extend(refused);
        work
    }

    /// Whether files have changed for the note with this number, and still are that way as far
    /// as we know. What the agent says about it is no proof.
    pub fn has_done(&self, id: OrderId) -> bool {
        let is_it = |point: &Open| point.order() == Some(id);
        self.done_notes.contains(&id) || self.carried_out.iter().any(is_it)
    }

    /// The done notes once all that was carried out is pushed too.
    pub(super) fn done_with_push(&self) -> Vec<OrderId> {
        let is_note = |point: &&Open| matches!(point, Open::Noted { .. });
        let new = self.carried_out.iter().filter(is_note);
        let mut done = self.done_notes.clone();
        done.extend(new.filter_map(Open::order));
        done.sort_unstable();
        let too_many = done.len().saturating_sub(MOST_SEEN_NOTES);
        done.split_off(too_many)
    }

    /// Why the agent of this work can't get these notes too.
    pub fn why_not_noted(&self, notes: &[Noted]) -> Option<NotNoted> {
        let all = || notes_in(&self.open).chain(notes);
        let letters = |one: &Noted| one.note.body.chars().count();
        if !self.takes_orders() || self.phase.is_before_build() || self.is_split() {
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
    /// Asks about the notes that the agent has refused.
    pub(super) fn ask_about_notes(self, work: Work) -> Next {
        let points = work.refused_notes.iter().map(RefusedNote::point).collect();
        self.ask(work, Need::NotesRefused(points))
    }

    /// The user leaves the note with this number as it is, or wants it all the same. The agent
    /// begins once they have decided about all of them.
    pub(super) fn decide_note(self, work: Work, id: OrderId, is_wanted: bool) -> Next {
        let is_it = |one: &RefusedNote| one.id == id;
        let Some(at) = work.refused_notes.iter().position(is_it) else {
            return Next::rest(work);
        };
        let mut work = work;
        let RefusedNote { id, note, .. } = work.refused_notes.remove(at);
        if is_wanted {
            let may_not_fit = note.may_not_fit || work.is_ahead_of(&note);
            let note = Noted {
                may_not_fit,
                is_wanted,
                ..note
            };
            work.open.push(Open::Noted { id, note });
        }
        let Some(Hold::Needs(Need::NotesRefused(asked))) = &mut work.hold else {
            return Next::rest(work);
        };
        asked.retain(|point| point.order() != Some(id));
        if !asked.is_empty() {
            Next::rest(work)
        } else if work.open.iter().any(|point| point.order().is_some()) {
            self.begin_with(work, |work| work)
        } else {
            self.look_anew(new_rounds(start_afresh(work)))
        }
    }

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
                let may_not_fit = note.may_not_fit || work.is_ahead_of(&note);
                let note = Noted {
                    may_not_fit,
                    ..note
                };
                with_order(work, |id| Open::Noted { id, note })
            })
        })
    }
}
