//! The places of the fixes.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tokio::task::spawn_blocking;

use super::beside::Beside;
use super::failure::{failed, question};
use super::fix_place::{FixPlace, NotDropped, all_in};
use super::since_main::RemoteWaits;
use super::{GitFolders, commit_of, quiet, untouched_since, without_stop};
use crate::clean::clean;
use crate::domain::Sha;
use crate::domain::work::{WorkId, WorkPlace};
use crate::engine::create::on_disk;
use crate::engine::fixes::{FixFolders, Taken};
use crate::engine::works::{Failure, FolderHands, Folders, Start};

const HAS_BEGUN: &str = "Somebody has changed files in the folder of this fix already. Drop the fix, \
     then ask for a new one";
const AT_ANOTHER: &str = "The folder of this fix is at another commit than the pull request. Drop \
     the fix, then ask for a new one";
const STILL_RUNS: &str =
    "The agent of this fix still runs from before. Wait a moment, then try again";

impl GitFolders {
    /// The same folders, for the steps in the place of this fix.
    pub(super) fn at_fix(&self, id: &WorkId) -> Self {
        let place = FixPlace::new(self.linked.data_dir(), *id);
        Self {
            linked: self.linked.for_fix(place),
            runner: Arc::clone(&self.runner),
            temps: self.temps.clone(),
            pictures: self.pictures.clone(),
            home: self.home.clone(),
            waits: RemoteWaits::default(),
            lost: Mutex::default(),
        }
    }
}

#[async_trait]
impl FixFolders for GitFolders {
    fn of_fix(&self, id: &WorkId) -> Arc<dyn FolderHands> {
        Arc::new(self.at_fix(id))
    }

    async fn begin_fix(&self, fix: &WorkPlace, head: &Sha) -> Result<Start, Failure> {
        let head = commit_of(head)?;
        let steps = self.at_fix(&fix.id);
        let folders = steps.linked.newest(&fix.repo).await?;
        match folders.store().tip(&fix.branch).await.map_err(failed)? {
            Some(tip) if tip == head => {}
            Some(_) => {
                return Err(question(format!(
                    "The branch {} in {} has another newest commit than the pull request. \
                     Somebody has pushed, or the pull request comes from a fork. Look at the \
                     comment again, and ask for a fix again if it still needs one",
                    clean(&fix.branch),
                    clean(&fix.repo)
                )));
            }
            None => {
                return Err(question(format!(
                    "The branch {} isn't in {} on GitHub, so cruisectl can't change it. It was \
                     deleted, or it is in a fork",
                    clean(&fix.branch),
                    clean(&fix.repo)
                )));
            }
        }
        if !steps.is_quiet(fix).await? {
            return Err(Failure {
                why: quiet::with_way_out(STILL_RUNS),
                again: true,
            });
        }
        // It takes the folder that is there.
        let made = folders.adopt_at(&fix.branch, &head).await;
        let folder = made.map_err(failed)?.folder;
        let newest = folders.newest(&folder).await.map_err(failed)?;
        if newest.commit != head {
            return Err(question(AT_ANOTHER));
        }
        let start = untouched_since(&folders, &folder, &head).await?;
        start.ok_or_else(|| question(HAS_BEGUN))
    }

    async fn take_fix(&self, fix: &WorkPlace, head: &Sha, message: &str) -> Result<Taken, Failure> {
        self.at_fix(&fix.id).take(fix, head, message).await
    }

    async fn drop_fix(&self, id: &WorkId) -> Result<(), Failure> {
        let place = FixPlace::new(self.linked.data_dir(), *id);
        let dropped = on_disk(move || place.drop()).await;
        let dropped = dropped.map_err(|why| Failure {
            why: without_stop(&why),
            again: true,
        })?;
        dropped.map_err(|why| Failure {
            why: why.to_string(),
            again: true,
        })
    }

    async fn keep_fixes(&self, known: &[WorkId]) {
        let data_dir = self.linked.data_dir().to_path_buf();
        let list = data_dir.clone();
        // Without a limit: a fix that begins after this must not be in the list.
        let mut old = match spawn_blocking(move || all_in(&list)).await {
            Ok(Ok(all)) => all,
            Ok(Err(error)) => {
                tracing::warn!("could not look for old fixes: {}", error.kind());
                return;
            }
            Err(_) => return,
        };
        old.retain(|found| found.is_rest || !known.contains(&found.id));
        let delete = move || {
            let deleted = old.iter().map(|found| found.delete(&data_dir));
            deleted.filter_map(Result::err).collect::<Vec<_>>()
        };
        match on_disk(delete).await {
            Ok(kept) => kept.iter().for_each(warn),
            Err(why) => tracing::warn!("still deleting old fixes: {why}"),
        }
    }
}

/// The next start tries again.
fn warn(why: &NotDropped) {
    let why = match why {
        NotDropped::InUse => "something still runs in it".into(),
        NotDropped::Mounted => "something is mounted in it".into(),
        NotDropped::Disk(error) => error.kind().to_string(),
    };
    tracing::warn!("could not delete an old fix: {why}");
}

/// Runs on the thread of the work folders, and so do the steps of a fix.
#[async_trait]
impl FixFolders for Beside<GitFolders> {
    fn of_fix(&self, id: &WorkId) -> Arc<dyn FolderHands> {
        Arc::new(self.with(|inner| inner.at_fix(id)))
    }

    async fn begin_fix(&self, fix: &WorkPlace, head: &Sha) -> Result<Start, Failure> {
        let (fix, head) = (fix.clone(), head.clone());
        self.run(|inner| async move { inner.begin_fix(&fix, &head).await })
            .await
    }

    async fn take_fix(&self, fix: &WorkPlace, head: &Sha, message: &str) -> Result<Taken, Failure> {
        let (fix, head, message) = (fix.clone(), head.clone(), message.to_owned());
        self.run(|inner| async move { inner.take_fix(&fix, &head, &message).await })
            .await
    }

    async fn drop_fix(&self, id: &WorkId) -> Result<(), Failure> {
        let id = *id;
        self.run(|inner| async move { inner.drop_fix(&id).await })
            .await
    }

    async fn keep_fixes(&self, known: &[WorkId]) {
        let known = known.to_vec();
        let kept = self.run(|inner| async move {
            inner.keep_fixes(&known).await;
            Ok(())
        });
        if let Err(failure) = kept.await {
            tracing::warn!("could not look for old fixes: {}", failure.why);
        }
    }
}
