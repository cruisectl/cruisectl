//! A work whose change is too big becomes several pull requests, one after the other.
//!
//! Each part but the last is a work of its own. The work that was split has everything and
//! waits for them. It is the last part itself: what is left of it once the others are merged.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::turn::Turn;
use super::{Event, Facts, Hold, Need, Next, Phase, PrState, Why, Wish, Work, WorkId};

/// Which part of another work this one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartOf {
    /// The work that was split.
    pub split: WorkId,
    /// The first one has 1.
    pub number: u8,
    /// How many there are, with the work that was split.
    pub of: u8,
}

impl fmt::Display for PartOf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "part {} of {}", self.number, self.of)
    }
}

/// A part that the work which was split has to wait for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub number: u8,
    pub state: PartState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartState {
    /// It hasn't ended, or not even begun.
    Open,
    Merged,
    /// It was dropped, and the user hasn't said yet what becomes of its files.
    Dropped,
    /// It was dropped, and its files stay in the work that was split.
    Kept,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartEnd {
    Merged,
    Dropped,
}

/// Whether a work with these parts still waits for one of them.
pub(super) fn is_waiting(parts: &[Part]) -> bool {
    let waits = |part: &Part| matches!(part.state, PartState::Open | PartState::Dropped);
    parts.iter().any(waits)
}

impl Work {
    /// Whether it was split and can't go on before all other parts are over.
    pub fn is_split(&self) -> bool {
        !self.phase.is_over() && is_waiting(&self.parts)
    }

    /// Whether it still has to hear how this part ends.
    pub fn waits_for_part(&self, number: u8) -> bool {
        let is_it = |part: &Part| part.number == number && part.state == PartState::Open;
        !self.phase.is_over() && self.parts.iter().any(is_it)
    }

    /// All parts, with this work as the last one.
    fn count_parts(&self) -> u8 {
        let last = self.parts.iter().map(|part| part.number).max();
        last.unwrap_or(0).saturating_add(1)
    }

    /// Whether GitHub has all of it as a draft, and nothing is under way. A part is never split
    /// again, and neither is a work that was split before.
    fn can_be_split(&self) -> bool {
        let rests = matches!(self.phase, Phase::Checking | Phase::Clean);
        let is_free = self.hold.is_none() && self.step.is_none();
        let is_draft = self.pr.is_some() && !self.is_ready;
        let is_whole = self.part.is_none() && self.parts.is_empty();
        let is_pushed = self.pushed.is_some() && self.left_over().is_none();
        rests && is_free && is_draft && is_whole && is_pushed
    }
}

impl Turn<'_> {
    pub(super) fn split(self, work: Work, of: u8) -> Next {
        if of < 2 || !work.can_be_split() {
            return Next::rest(work);
        }
        let state = PartState::Open;
        let parts = (1..of).map(|number| Part { number, state }).collect();
        let work = self.enter(work, Phase::Checking);
        self.go_on_split(Work { parts, ..work })
    }

    /// Nothing begins before the last part is over: the parts are taken from what the work
    /// has now.
    pub(super) fn while_split(self, work: Work, event: &Event) -> Next {
        match event {
            Event::PartEnded { number, end } => self.part_ended(work, *number, *end),
            Event::Facts(facts) => self.facts_while_split(work, facts),
            Event::User(Wish::Drop) => self.finish(work, Phase::Dropped),
            Event::User(Wish::Pause) if work.hold.is_none() => self.hold(work, Hold::Paused),
            Event::User(Wish::Go) => self.go_on_with_parts(work),
            _ => Next::rest(work),
        }
    }

    fn part_ended(self, work: Work, number: u8, end: PartEnd) -> Next {
        if !work.waits_for_part(number) {
            return Next::rest(work);
        }
        let state = match end {
            PartEnd::Merged => PartState::Merged,
            PartEnd::Dropped => PartState::Dropped,
        };
        let work = with_state(work, number, state);
        match (&work.hold, end) {
            // A question is stronger than a pause.
            (None, _) | (Some(Hold::Paused), PartEnd::Dropped) => {
                self.go_on_split(Work { hold: None, ..work })
            }
            _ => Next::rest(work),
        }
    }

    /// Only a merge changes something now. The rest is looked at once it goes on.
    fn facts_while_split(self, work: Work, facts: &Facts) -> Next {
        let is_ready = facts.pr == PrState::Ready;
        let work = Work { is_ready, ..work };
        if facts.pr == PrState::Merged {
            self.finish(work, Phase::Merged)
        } else {
            Next::rest(work)
        }
    }

    /// The user goes on after a pause or a question. The files of a dropped part are still in
    /// the work, so nothing has to be done to keep them.
    fn go_on_with_parts(self, work: Work) -> Next {
        let work = match work.hold {
            None => return Next::rest(work),
            Some(Hold::Needs(Need::PartDropped { number, .. })) => {
                with_state(work, number, PartState::Kept)
            }
            Some(_) => work,
        };
        self.go_on_split(Work { hold: None, ..work })
    }

    /// Asks about a dropped part, waits for the next one, or goes on after the last.
    fn go_on_split(self, work: Work) -> Next {
        let of = work.count_parts();
        let first = |state| work.parts.iter().find(|part| part.state == state);
        if let Some(&Part { number, .. }) = first(PartState::Dropped) {
            self.ask(work, Need::PartDropped { number, of })
        } else if let Some(&Part { number, .. }) = first(PartState::Open) {
            Next::rest(self.wait(work, Why::Part { number, of }))
        } else {
            self.proceed(Work { wait: None, ..work })
        }
    }
}

fn with_state(work: Work, number: u8, state: PartState) -> Work {
    let parts = work.parts.iter().map(|part| {
        let is_it = part.number == number;
        if is_it {
            Part { state, ..*part }
        } else {
            *part
        }
    });
    Work {
        parts: parts.collect(),
        ..work
    }
}
