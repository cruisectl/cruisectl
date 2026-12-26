//! What the look before a push has found, for whoever judges the pull request after it.

use super::deeds::no_look;
use super::shelf::WorkState;
use super::words::Words;
use crate::domain::work::{Facts, Found};
use crate::domain::{Gap, JudgedChecks, PrId};
use crate::ports::{GitHub, PortError};
use crate::store::SavedWork;

/// What nobody could read for the moment.
const MAIN: &str = "the main branch of the repo";

/// `None` if nobody knows what the pushed commit changes about the checks. The newest look is
/// about the newest commit, so it tells nothing about the pushed one while another is only here.
fn judged(saved: &SavedWork) -> Option<JudgedChecks> {
    let work = &saved.work;
    let head = work.pushed.clone().filter(|_| work.head == work.pushed)?;
    let open = saved.beside.weakened.as_ref()?.iter();
    let open = open.filter(|seen| seen.agreed.is_none());
    Some(JudgedChecks {
        head,
        open: open.map(|seen| seen.change.id().clone()).collect(),
    })
}

impl WorkState {
    /// The same with the pull request that it is about.
    pub fn judged(&self) -> Option<(PrId, JudgedChecks)> {
        let pr = self.saved.work.pr.clone()?;
        Some((pr, judged(&self.saved)?))
    }
}

impl Words {
    /// Puts this in the place of what only GitHub says about a pull request into `base`. The
    /// look before the push has compared all files with the main branch, so for another target
    /// it doesn't know all that changes.
    pub(super) async fn add_judged(
        &self,
        github: &dyn GitHub,
        saved: &SavedWork,
        base: Option<&str>,
        facts: &mut Facts,
    ) {
        let evidence = &mut facts.evidence;
        let Some(checks) = judged(saved).filter(|checks| checks.head == evidence.head) else {
            return;
        };
        facts.weakened = checks.open;
        if evidence.changed_checks.is_empty() {
            return;
        }
        match github.about_repo(&saved.work.repo).await {
            Ok(about) if base == Some(about.base.as_str()) => evidence.changed_checks.clear(),
            // The second is our own line of requests, which is only full for a moment.
            Err(error)
                if no_look(&error) == Found::Unclear || matches!(error, PortError::NotSent(_)) =>
            {
                evidence.gaps.push(Gap::SourceFailed(MAIN.into()));
            }
            // Its files then stay a question for the user.
            Ok(_) | Err(_) => {}
        }
    }
}
