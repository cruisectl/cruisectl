//! Cleans up the work folders of stories that are done, without being asked.

use std::sync::Arc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use tokio::time::sleep;

use super::folders::{MadeFolder, REST};
use super::live::{Claim, HeldBy};
use super::put_back::NO_WORKS;
use super::{FinishedFolders, Host};
use crate::clean::clean;
use crate::domain::{Pr, PrState, Sha};
use crate::engine::Engine;
use crate::engine::works::{Book, Clock};
use crate::store::LostWork;

/// A look asks the remote of each folder that may go.
const BETWEEN: SignedDuration = SignedDuration::from_hours(24);
/// The time that a pause takes stands still while the computer sleeps, unlike the clock.
const PAUSE: Duration = Duration::from_secs(60 * 60);

/// The work folders that can go some day, and when to look for them.
pub struct FinishedLooks {
    pub folders: Arc<dyn FinishedFolders>,
    pub clock: Arc<dyn Clock>,
    /// Until it looks at the clock again.
    pub pause: Duration,
}

impl FinishedLooks {
    pub fn new(folders: Arc<dyn FinishedFolders>, clock: Arc<dyn Clock>) -> Self {
        Self {
            folders,
            clock,
            pause: PAUSE,
        }
    }
}

impl Engine {
    /// Looks once after the start and then each day. Whatever has to stay is looked at again.
    pub(super) async fn look_after_finished(&self, host: &Host) {
        let Some(looks) = &host.finished else {
            return;
        };
        let mut last = None;
        loop {
            let now = looks.clock.now();
            if is_due(last, now) {
                self.put_finished_away(host, now).await;
                last = Some(now);
            }
            sleep(looks.pause).await;
        }
    }

    pub(super) async fn put_finished_away(&self, host: &Host, now: Timestamp) {
        let Some(FinishedLooks { folders, .. }) = &host.finished else {
            return;
        };
        let made = match folders.made().await {
            Ok(made) => made,
            Err(failure) => {
                tracing::warn!("no finished work folder was looked for: {}", failure.why);
                return;
            }
        };
        for folder in made {
            let snapshot = self.updates().borrow().clone();
            let Some(merged) = merged_from(&snapshot.prs, &folder, now) else {
                continue;
            };
            let claim = self.claim_unused(host, &folder, now).await;
            let gone = match &claim {
                Ok(_) => folders.put_away(&folder, &merged, now).await,
                Err(why) => {
                    tracing::info!("a finished work folder stays: {why}");
                    continue;
                }
            };
            let branch = clean(&folder.branch);
            match gone {
                Ok(path) => tracing::info!(
                    "the pull request of {branch} was merged, so its work folder is in {} now",
                    path.display()
                ),
                Err(failure) => tracing::info!(
                    "the finished work folder of {branch} stays: {}",
                    failure.why
                ),
            }
        }
    }

    /// Nobody can begin there for as long as the claim is held. Fails if anybody works there or
    /// did so lately, or if nobody knows.
    async fn claim_unused(
        &self,
        host: &Host,
        folder: &MadeFolder,
        now: Timestamp,
    ) -> Result<Option<Claim>, String> {
        let MadeFolder { repo, branch, path } = folder;
        let claim = self
            .claim_alone(host, repo, branch, HeldBy::CleanUp)
            .await?;
        // One that can't be read may not be over.
        let lost = self.book().lost().await.map_err(|_| NO_WORKS)?;
        let is_there =
            |work: &LostWork| work.branch == *branch && work.repo.eq_ignore_ascii_case(repo);
        if lost.iter().any(is_there) {
            let branch = clean(branch);
            return Err(format!("the work on {branch} can't be read"));
        }
        let week_ago = now.checked_sub(REST).unwrap_or(Timestamp::MIN);
        if self.lock().own.was_used_since(path, week_ago) {
            let branch = clean(branch);
            return Err(format!("somebody has used the one of {branch} lately"));
        }
        Ok(claim)
    }
}

/// A clock that was set back says nothing about how long it is.
fn is_due(last: Option<Timestamp>, now: Timestamp) -> bool {
    last.is_none_or(|last| now.duration_since(last).abs() >= BETWEEN)
}

/// The commit that was merged from the branch of this folder, if that is long enough ago and
/// nothing came after it.
fn merged_from(prs: &[Pr], folder: &MadeFolder, now: Timestamp) -> Option<Sha> {
    let is_of =
        |pr: &&Pr| pr.branch == folder.branch && pr.id.repo.eq_ignore_ascii_case(&folder.repo);
    let of_branch = || prs.iter().filter(is_of);
    if of_branch().any(Pr::is_open) {
        return None;
    }
    let last = of_branch().max_by_key(|pr| pr.state.ended())?;
    match last.state {
        PrState::Merged(at) if now.duration_since(at) >= REST => Some(last.head.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::domain::PrState;
    use crate::domain::fixtures::{at, pr};
    use crate::engine::hosting::folders::REST;

    fn folder() -> MadeFolder {
        MadeFolder {
            // As the settings call it.
            repo: "Shop/Pay".into(),
            branch: "feat/card".into(),
            path: "/work/feat-card".into(),
        }
    }

    fn ended(number: u32, state: PrState) -> Pr {
        Pr {
            branch: "feat/card".into(),
            state,
            ..pr(number)
        }
    }

    #[test]
    fn it_looks_once_a_day_by_the_clock() {
        let now = at(8);
        assert!(is_due(None, now));
        let second = SignedDuration::from_secs(1);
        assert!(!is_due(Some(now), now + BETWEEN - second));
        assert!(is_due(Some(now), now + BETWEEN));
        // The clock was wrong before.
        assert!(is_due(Some(now + BETWEEN), now));
    }

    #[test]
    fn a_merge_counts_after_a_week() {
        let merged = [ended(1, PrState::Merged(at(8)))];
        let week = at(8) + REST;
        let head = Some(merged[0].head.clone());
        assert_eq!(merged_from(&merged, &folder(), week), head);
        let early = week - SignedDuration::from_secs(1);
        assert_eq!(merged_from(&merged, &folder(), early), None);
    }

    #[test]
    fn a_pull_request_that_was_only_closed_never_counts() {
        let late = at(8) + REST + REST;
        let closed = ended(1, PrState::Closed(at(8)));
        assert_eq!(merged_from(&[closed], &folder(), late), None);
        assert_eq!(merged_from(&[], &folder(), late), None);
    }

    /// Somebody goes on with the branch.
    #[test]
    fn only_the_last_pull_request_of_a_branch_counts() {
        let late = at(8) + REST + REST;
        let merged = ended(1, PrState::Merged(at(8)));
        let after = |state| merged_from(&[merged.clone(), ended(2, state)], &folder(), late);
        assert_eq!(after(PrState::Open), None);
        assert_eq!(after(PrState::Closed(at(9))), None);
        assert_eq!(after(PrState::Merged(late)), None);
        assert_eq!(after(PrState::Closed(at(7))), Some(merged.head.clone()));
        let second = ended(2, PrState::Merged(at(9)));
        assert_eq!(after(second.state), Some(second.head));
    }

    #[test]
    fn a_merge_of_another_branch_or_repo_says_nothing() {
        let late = at(8) + REST + REST;
        let other = Pr {
            branch: "feat/cards".into(),
            ..ended(1, PrState::Merged(at(8)))
        };
        let mut elsewhere = ended(1, PrState::Merged(at(8)));
        elsewhere.id.repo = "shop/other".into();
        assert_eq!(merged_from(&[other, elsewhere], &folder(), late), None);
    }
}
