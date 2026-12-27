//! How a work went so far, for the figures about the loop. Nothing here decides what a work
//! does.

use jiff::Timestamp;

use crate::domain::numbers::{Corrected, End, Ending, Model, Ran, Stop, StopKind, WorkRecord};
use crate::domain::work::{Event, Phase, Spent, Work};
use crate::store::SavedWork;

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
            corrected: match record.corrected {
                Corrected::NeverClean if after.phase == Phase::Clean => Corrected::Unknown,
                corrected => corrected,
            },
            ..record
        })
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
            (known, None) => known,
            // Another one can have run before.
            (known, Some(_)) if !is_complete => known,
            (Model::Unknown, Some(new)) => new.clone(),
            (known, Some(new)) if known == *new => known,
            _ => Model::Several,
        };
        Ran { model, ..ran }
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

    /// With each new kind of stop. The hold before can be one that nobody has noted: a work
    /// that can't be read is held without any event.
    fn stops(&self, mut stops: Vec<Stop>) -> Vec<Stop> {
        let kind = |work: &Work| work.hold.as_ref().map(StopKind::of);
        let before = kind(&self.before.work).filter(|_| self.before.work.has_begun());
        let last = stops.last().map(|stop| stop.kind);
        let missed = before.filter(|before| last != Some(*before));
        let new = kind(&self.after.work).filter(|after| before != Some(*after));
        let at = self.now;
        stops.extend(missed.into_iter().chain(new).map(|kind| Stop { kind, at }));
        stops
    }
}

/// What a saved work has if nobody could read its costs.
fn is_lost(spent: &Spent) -> bool {
    spent.seconds == 0 && !spent.is_price_complete
}
