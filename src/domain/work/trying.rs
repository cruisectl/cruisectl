//! When an agent tries the app, and where that leads.
//!
//! It is the last look at a commit, because it costs the most: the checks, our review and the
//! user have to be done with it. What a trial finds goes the way of a finding of the review.

use super::turn::Turn;
use super::{Counts, Facts, FindingId, Need, Next, Step, Verdict, Work, Yield};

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
    facts.findings.iter().flatten().cloned()
}

/// Whether an agent has to try the app before the work is clean.
pub(super) fn wants_trial(_work: &Work, _facts: &Facts) -> bool {
    false
}

impl Turn<'_> {
    pub(super) fn tried_app(self, work: Work, _result: &Yield) -> Next {
        self.check(work)
    }
}
