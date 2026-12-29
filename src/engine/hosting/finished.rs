//! Cleans up the work folders of stories that are done, without being asked.

use std::time::Duration;

use jiff::Timestamp;

use super::Host;
use super::folders::{MadeFolder, REST};
use super::live::HeldBy;
use crate::clean::clean;
use crate::domain::{Pr, PrState, Sha};
use crate::engine::Engine;

/// A look asks the remote of each folder that may go.
const PAUSE: Duration = Duration::from_secs(24 * 60 * 60);

impl Engine {
    /// Looks once after the start and then each day. Whatever has to stay is looked at again.
    pub(super) async fn look_after_finished(&self, host: &Host) {
        while host.finished.is_some() {
            self.put_finished_away(host, Timestamp::now()).await;
            tokio::time::sleep(PAUSE).await;
        }
    }

    pub(super) async fn put_finished_away(&self, host: &Host, now: Timestamp) {
        let Some(finished) = &host.finished else {
            return;
        };
        let made = match finished.made().await {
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
            let MadeFolder { repo, branch } = &folder;
            let claim = self.claim_alone(host, repo, branch, HeldBy::CleanUp).await;
            let gone = match &claim {
                Ok(_) => finished.put_away(&folder, &merged, now).await,
                Err(why) => {
                    tracing::info!("a finished work folder stays: {why}");
                    continue;
                }
            };
            let branch = clean(branch);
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
