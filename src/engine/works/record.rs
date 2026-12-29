//! How a work went so far, for the figures about the loop. Nothing here decides what a work
//! does.

use jiff::Timestamp;

use crate::domain::numbers::{
    CleanPoint, Corrected, End, Ending, Model, Ran, Stop, StopKind, WorkRecord,
};
use crate::domain::work::{Event, Hold, Need, Phase, Spent, StepRecord, Wish, Work};
use crate::store::{Beside, SavedWork};

/// A change of a work.
pub(super) struct Change<'a> {
    pub before: &'a SavedWork,
    pub after: &'a SavedWork,
    /// `None` for a start of the engine.
    pub event: Option<&'a Event>,
    /// The model of an agent that has written something.
    pub model: Option<&'a Model>,
    pub now: Timestamp,
}

impl Change<'_> {
    /// The record after this change. `None` before the first step, and for a work that was over
    /// before anybody kept records.
    pub fn record(&self, known: Option<&WorkRecord>) -> Option<WorkRecord> {
        let (before, after) = (&self.before.work, &self.after.work);
        let record = match known {
            Some(known) => known.clone(),
            None => self.first()?,
        };
        let counted = after.counts.rounds.saturating_sub(before.counts.rounds);
        Some(WorkRecord {
            ran: self.ran(record.ran, record.began.is_some()),
            end: record.end.or_else(|| self.end()),
            stops: self.stops(record.stops),
            rounds: record.rounds.map(|rounds| rounds.saturating_add(counted)),
            // Once a part of it got lost, nobody can tell the sum any more.
            spent: record
                .spent
                .filter(|spent| *spent == before.spent)
                .map(|_| after.spent),
            corrected: self.corrected(record.corrected),
            ..record
        })
    }

    fn corrected(&self, known: Corrected) -> Corrected {
        let after = &self.after.work;
        let known = match (known, self.event) {
            // Nobody has looked since.
            (Corrected::NeverClean, _) if after.phase == Phase::Clean => Corrected::Unknown,
            (Corrected::NeverClean, _) => known,
            (_, Some(Event::Facts(facts))) => known.and_now(facts.corrected),
            _ if self.after.beside.clean.is_some() && self.is_sent_back() => known.sent_back(),
            _ => known,
        };
        // Nobody looks at GitHub as long as the user has it.
        if after.hold == Some(Hold::TakenOver) {
            known.unwatched()
        } else {
            known
        }
    }

    /// Whether the user has given the agent something to change.
    fn is_sent_back(&self) -> bool {
        let (before, after) = (&self.before.work, &self.after.work);
        match self.event {
            Some(Event::User(Wish::SendBack(_) | Wish::SendNotes { .. } | Wish::Pick(_))) => {
                after.open != before.open
            }
            // While a step runs, that can leave the work as it is.
            Some(Event::User(Wish::Decide { is_wanted, .. })) => {
                *is_wanted && !before.phase.is_over()
            }
            _ => false,
        }
    }

    /// As it was before this change.
    fn first(&self) -> Option<WorkRecord> {
        let (before, after) = (&self.before.work, &self.after.work);
        if !after.has_begun() || before.phase.is_over() {
            return None;
        }
        // Of one that is older than its record, nobody knows what was before.
        let is_new = !before.has_begun();
        let account = self.after.beside.account.as_ref();
        Some(WorkRecord {
            work: after.id,
            site: account.map(|account| account.site.to_ascii_lowercase()),
            story: after.story.clone(),
            repo: after.repo.clone(),
            ran: Ran {
                agent: self.after.beside.agent.clone(),
                model: Model::Unknown,
            },
            began: is_new.then_some(self.now),
            end: None,
            stops: Vec::new(),
            has_all_stops: is_new,
            rounds: is_new.then_some(0),
            spent: Some(before.spent).filter(|spent| !is_lost(spent)),
            corrected: if is_new {
                Corrected::NeverClean
            } else {
                Corrected::Unknown
            },
        })
    }

    fn ran(&self, ran: Ran, is_complete: bool) -> Ran {
        let model = match (ran.model, self.model) {
            // Another one can have run before.
            (known, _) if !is_complete => known,
            (_, None) if self.has_lost_a_run() => Model::Several,
            (known, None) => known,
            (Model::Unknown, Some(new)) => new.clone(),
            (known, Some(new)) if known == *new => known,
            _ => Model::Several,
        };
        Ran { model, ..ran }
    }

    /// Whether an agent may have written something, and nobody has heard which model it was.
    /// That is so after a kill. A step that we stop is looked at too, but its end was told
    /// before, and so it is counted already.
    fn has_lost_a_run(&self) -> bool {
        let is_writer = |open: &&StepRecord| open.step.needs_agent() && !open.step.is_apart();
        let Some(open) = self.before.work.step.as_ref().filter(is_writer) else {
            return false;
        };
        let has_none = match self.event {
            Some(Event::Ended { .. }) => true,
            Some(Event::Found { spent, .. }) => *spent == Some(Spent::NO_AGENT),
            _ => false,
        };
        let now = self.after.work.step.as_ref();
        !has_none && !open.is_counted && now.is_none_or(|now| now.id != open.id || now.is_counted)
    }

    fn end(&self) -> Option<End> {
        let how = match self.after.work.phase {
            Phase::Merged => Ending::Merged,
            // Only GitHub tells that somebody has closed it.
            Phase::Dropped if matches!(self.event, Some(Event::Facts(_))) => Ending::ClosedWithTeam,
            Phase::Dropped => Ending::Dropped,
            _ => return None,
        };
        let at = Some(self.now);
        Some(End { how, at })
    }

    /// With each new stop. The hold before can be one that nobody has noted: a work can be
    /// older than its record, and one that can't be read is held without any event.
    fn stops(&self, mut stops: Vec<Stop>) -> Vec<Stop> {
        let (before, after) = (&self.before.work, &self.after.work);
        if let Some(hold) = &before.hold {
            let kind = StopKind::of(hold);
            let is_unread = kind == StopKind::NotReadable;
            let is_noted = |last: &Stop| {
                // The same can happen again after a yes, and nothing else tells. If the clock
                // was wrong, that doesn't tell either.
                let is_the_same = last.at >= before.since || before.since > self.now;
                last.kind == kind && (!is_unread || is_the_same)
            };
            if !stops.last().is_some_and(is_noted) {
                // It can't be read since this start, whatever it says itself.
                let is_known = !is_unread && before.since != Timestamp::UNIX_EPOCH;
                let at = if is_known { before.since } else { self.now };
                stops.push(Stop { kind, at });
            }
        }
        if let Some(hold) = after.hold.as_ref().filter(|hold| self.is_new(hold)) {
            let kind = StopKind::of(hold);
            let at = self.now;
            stops.push(Stop { kind, at });
        }
        stops
    }

    /// Whether the user is needed once more. A yes that leads straight to the same question is
    /// part of the first stop, and so is a question that only says more by now.
    fn is_new(&self, hold: &Hold) -> bool {
        let Some(before) = &self.before.work.hold else {
            return true;
        };
        let is_other_kind = StopKind::of(before) != StopKind::of(hold);
        let Some(Event::User(wish)) = self.event else {
            return is_other_kind;
        };
        // Whoever sends it to the team hears only of the points that they didn't know.
        let is_with_team = matches!(before, Hold::Needs(Need::NotCleanWithTeam(_)));
        let is_part = match wish {
            Wish::Accept(_)
            | Wish::Decide { .. }
            | Wish::LeaveRest(_)
            | Wish::DecideLoss { .. }
            | Wish::SetCheck { .. } => true,
            Wish::Sent(_) => is_with_team,
            _ => false,
        };
        is_other_kind || !is_part && before != hold
    }
}

/// With the moment in which the work became clean, if that is the first time. If it may have
/// been clean before anybody noted it, there is none: what was done since then would be missing.
pub(super) fn with_clean_point(
    beside: Beside,
    known: Option<&WorkRecord>,
    after: &Work,
    at: Timestamp,
) -> Beside {
    let never = known.is_some_and(|record| record.corrected == Corrected::NeverClean);
    if !never || after.phase != Phase::Clean {
        return beside;
    }
    let commit = after.pushed.clone();
    let clean = commit.map(|commit| CleanPoint { commit, at });
    Beside { clean, ..beside }
}

/// What a saved work has if nobody could read its costs.
fn is_lost(spent: &Spent) -> bool {
    spent.seconds == 0 && !spent.is_price_complete
}
