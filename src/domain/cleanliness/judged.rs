//! What our own look at a commit changes about "clean".
//!
//! GitHub only tells that files changed that decide what is checked. Of a commit that an
//! agent made here, the engine knows more: it has looked for weakened checks before the push,
//! and has asked the user about each of them.

use super::{Cleanliness, Flaw, Gap, in_order, judged};
use crate::domain::Sha;
use crate::domain::weakened::WeakId;

/// What the engine has found out about the checks that a commit changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JudgedChecks {
    pub head: Sha,
    /// The weakened checks that nobody has given a reason for.
    pub open: Vec<WeakId>,
}

impl Cleanliness {
    /// The same with what the engine has found out. It has compared the commit with the main
    /// branch, so it only knows all of the changed files if the pull request goes there.
    #[must_use]
    pub fn with_judged(&self, checks: &JudgedChecks, head: &Sha, goes_to_main: bool) -> Self {
        let is_about_another = matches!(self, Self::Clean(its) if its != head);
        if checks.head != *head || is_about_another {
            return self.clone();
        }
        let open = checks.open.iter().cloned().map(Flaw::Weakened);
        let flaws = open.chain(self.flaws().iter().cloned());
        let is_settled = |gap: &&Gap| goes_to_main && matches!(gap, Gap::ChecksChanged(_));
        let gaps = self.gaps().iter().filter(|gap| !is_settled(gap));
        judged(in_order(flaws), in_order(gaps.cloned()), head)
    }
}
