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
    /// Its own work, once it has begun and this one has heard of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<WorkId>,
}

impl Part {
    /// Whether that work is this part of `split`. Until `split` has heard of it, only the part
    /// says so. After that it counts what `split` knows: an older version of cruisectl drops
    /// what the part says.
    fn is(&self, split: WorkId, id: WorkId, its: Option<PartOf>) -> bool {
        let says_so = |its: PartOf| its.split == split && its.number == self.number;
        self.work
            .map_or_else(|| its.is_some_and(says_so), |known| known == id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartState {
    /// It hasn't ended, or not even begun.
    Open,
    Merged,
    /// It was dropped, and the user hasn't said yet what becomes of its files.
    Dropped,
    /// Its work isn't there any more, so nobody knows whether it was merged, and the user hasn't
    /// said yet what becomes of its files.
    Gone,
    /// It ended without a merge as far as we know, and its files stay in the work that was split.
    Kept,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartEnd {
    Merged,
    Dropped,
    /// Its work isn't there any more.
    Gone,
}

/// Whether a work with these parts still waits for one of them.
pub(super) fn is_waiting(parts: &[Part]) -> bool {
    parts.iter().any(|part| !is_settled(part))
}

fn is_settled(part: &Part) -> bool {
    matches!(part.state, PartState::Merged | PartState::Kept)
}

/// Whether the work `split` with these parts waits for the end of that one.
pub(super) fn waits_for_work(
    parts: &[Part],
    split: WorkId,
    id: WorkId,
    its: Option<PartOf>,
) -> bool {
    let is_it = |part: &Part| part.state == PartState::Open && part.is(split, id, its);
    parts.iter().any(is_it)
}

impl Work {
    /// Whether it was split and can't go on before all other parts are over.
    pub fn is_split(&self) -> bool {
        !self.phase.is_over() && is_waiting(&self.parts)
    }

    /// Whether it still has to hear how this part ends.
    pub(super) fn waits_for_part(&self, number: u8) -> bool {
        let is_it = |part: &Part| part.number == number && part.state == PartState::Open;
        !self.phase.is_over() && self.parts.iter().any(is_it)
    }

    /// Whether it was split, and that work is a part whose end it still has to hear.
    pub fn waits_for(&self, other: &Self) -> bool {
        !self.phase.is_over() && waits_for_work(&self.parts, self.id, other.id, other.part)
    }

    /// The part that may begin now. One comes after the other, since each is taken from what
    /// those before it have left. `works` are all that there are, also those that are over: the
    /// end of one has to be heard before anything else begins.
    pub fn part_to_begin<'a>(&self, mut works: impl Iterator<Item = &'a Self>) -> Option<u8> {
        let next = self.parts.iter().find(|part| !is_settled(part))?;
        let is_new = next.state == PartState::Open && next.work.is_none();
        let may = !self.phase.is_over() && is_new && !works.any(|work| self.waits_for(work));
        may.then_some(next.number)
    }

    /// What it has to hear about its parts, with all works that there are.
    pub fn news_of_parts(&self, works: &[&Self]) -> Vec<Event> {
        let open = self.parts.iter().filter(|part| {
            let is_open = part.state == PartState::Open;
            is_open && !self.phase.is_over()
        });
        let news = open.filter_map(|part| {
            let number = part.number;
            let mut works = works.iter();
            let its = works.find(|work| part.is(self.id, work.id, work.part));
            let end = match (part.work, its) {
                (None, its) => {
                    let work = its?.id;
                    return Some(Event::PartBegan { number, work });
                }
                (Some(_), None) => PartEnd::Gone,
                (Some(_), Some(its)) => match its.phase {
                    Phase::Merged => PartEnd::Merged,
                    Phase::Dropped => PartEnd::Dropped,
                    _ => return None,
                },
            };
            Some(Event::PartEnded { number, end })
        });
        news.collect()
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
        let open = |number| Part {
            number,
            state: PartState::Open,
            work: None,
        };
        let parts = (1..of).map(open).collect();
        let work = self.enter(work, Phase::Checking);
        self.go_on_split(Work { parts, ..work })
    }

    /// Nothing begins before the last part is over: the parts are taken from what the work
    /// has now.
    pub(super) fn while_split(self, work: Work, event: &Event) -> Next {
        match event {
            Event::PartBegan { number, work: id } => Next::rest(began(work, *number, *id)),
            Event::PartEnded { number, end } => self.part_ended(work, *number, *end),
            Event::Facts(facts) => self.facts_while_split(work, facts),
            Event::User(Wish::Drop) => self.finish(work, Phase::Dropped),
            Event::User(Wish::Pause) if work.hold.is_none() => self.pause_split(work),
            Event::User(Wish::Go) => self.go_on_with_parts(work),
            _ => Next::rest(work),
        }
    }

    /// It keeps what it waits for. An older version of cruisectl can't read that and asks,
    /// instead of going on beside the parts, of which it knows nothing.
    fn pause_split(self, work: Work) -> Next {
        let wait = work.wait;
        let next = self.hold(work, Hold::Paused);
        let work = Work { wait, ..next.work };
        Next { work, ..next }
    }

    fn part_ended(self, work: Work, number: u8, end: PartEnd) -> Next {
        if !work.waits_for_part(number) {
            return Next::rest(work);
        }
        let state = match end {
            PartEnd::Merged => PartState::Merged,
            PartEnd::Dropped => PartState::Dropped,
            PartEnd::Gone => PartState::Gone,
        };
        let work = with_state(work, number, state);
        match (&work.hold, end) {
            // A question is stronger than a pause.
            (None, _) | (Some(Hold::Paused), PartEnd::Dropped | PartEnd::Gone) => {
                self.go_on_split(Work { hold: None, ..work })
            }
            (Some(Hold::Paused), PartEnd::Merged) => Next::rest(self.wait_for_part(work)),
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
            Some(Hold::Needs(Need::PartDropped { number, .. } | Need::PartGone { number, .. })) => {
                with_state(work, number, PartState::Kept)
            }
            Some(_) => work,
        };
        self.go_on_split(Work { hold: None, ..work })
    }

    /// Asks about a part that wasn't merged, waits for the next one, or goes on after the last.
    fn go_on_split(self, work: Work) -> Next {
        let of = work.count_parts();
        let mut parts = work.parts.iter();
        let need = parts.find_map(|&Part { number, state, .. }| match state {
            PartState::Dropped => Some(Need::PartDropped { number, of }),
            PartState::Gone => Some(Need::PartGone { number, of }),
            _ => None,
        });
        if let Some(need) = need {
            return self.ask(work, need);
        }
        let work = self.wait_for_part(work);
        if work.wait.is_some() {
            Next::rest(work)
        } else {
            self.proceed(work)
        }
    }

    /// Waits for the first part that is open, and for nothing if there is none. Also while it is
    /// held, see [`Self::pause_split`]: nobody looks for the end of a part by themselves.
    fn wait_for_part(self, work: Work) -> Work {
        let of = work.count_parts();
        let mut parts = work.parts.iter();
        match parts.find(|part| part.state == PartState::Open) {
            Some(&Part { number, .. }) => self.with_wait(work, Why::Part { number, of }),
            None => Work { wait: None, ..work },
        }
    }
}

fn began(work: Work, number: u8, id: WorkId) -> Work {
    change_part(work, number, |part| {
        let is_new = part.state == PartState::Open && part.work.is_none();
        let work = if is_new { Some(id) } else { part.work };
        Part { work, ..part }
    })
}

fn with_state(work: Work, number: u8, state: PartState) -> Work {
    change_part(work, number, |part| Part { state, ..part })
}

fn change_part(work: Work, number: u8, change: impl Fn(Part) -> Part) -> Work {
    let parts = work.parts.iter().map(|part| {
        if part.number == number {
            change(*part)
        } else {
            *part
        }
    });
    Work {
        parts: parts.collect(),
        ..work
    }
}
