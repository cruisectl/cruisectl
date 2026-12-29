//! When an agent tries the app, and where that leads.
//!
//! It is the last look at a commit, because it costs the most: the checks, our review and the
//! user have to be done with it. What a trial finds goes the way of a finding of the review.

use super::turn::Turn;
use super::{Counts, Facts, FindingId, Need, Next, Step, Work, Yield};

/// What trying the app of the pushed commit has shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrialFacts {
    /// The open findings that matter. `None` if there is no trial of this commit, or if nobody
    /// can read what it says.
    pub findings: Option<Vec<FindingId>>,
    /// The trial of this commit isn't enough: the agent has rejected something since that no
    /// other trial has seen, or it found more than we keep.
    pub wants_another: bool,
}

/// The findings of our reviewer and those of a trial.
pub(super) fn open_findings(facts: &Facts) -> impl Iterator<Item = FindingId> {
    let trial = facts
        .trial
        .iter()
        .filter_map(|trial| trial.findings.as_ref());
    facts.findings.iter().chain(trial).flatten().cloned()
}

/// Whether an agent has to try the app before the work is clean.
pub(super) fn wants_trial(work: &Work, facts: &Facts) -> bool {
    let is_enough = |trial: &TrialFacts| {
        work.tried == work.pushed && trial.findings.is_some() && !trial.wants_another
    };
    facts.trial.as_ref().is_some_and(|trial| !is_enough(trial))
}

impl Turn<'_> {
    /// Counts each trial, also one that found nothing to start. Or a setting that comes and goes
    /// would lead to a new one for ever.
    pub(super) fn tried_app(self, work: Work, result: &Yield) -> Next {
        let counts = Counts {
            trials: work.counts.trials.saturating_add(1),
            ..work.counts
        };
        let work = Work { counts, ..work };
        if *result == Yield::Tried && work.tried != work.pushed {
            // It tried something else, and would do so again.
            return self.ask(work, Need::StepUnclear(Step::Try));
        }
        self.check(work)
    }
}
