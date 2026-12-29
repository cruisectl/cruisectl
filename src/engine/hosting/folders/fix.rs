//! The places of the fixes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::{fs, io};

use async_trait::async_trait;
use uuid::Uuid;

use super::failure::{failed, question};
use super::since_main::RemoteWaits;
use super::{GitFolders, commit_of, quiet, untouched_since, without_stop};
use crate::clean::clean;
use crate::domain::Sha;
use crate::domain::work::{WorkId, WorkPlace};
use crate::engine::create::on_disk;
use crate::engine::fixes::FixFolders;
use crate::engine::works::{Failure, Folders, Start};
use crate::git::delete_folder;

/// In the data folder. In it, each fix has a folder that is named after its ID.
const FIXES: &str = "fixes";
/// What a program in one finds in place of the name of a story.
const NAME: &str = "cruisectl-fix";

const HAS_BEGUN: &str = "Somebody has changed files in the folder of this fix already. Drop the fix, \
     then ask for a new one";

impl GitFolders {
    fn at_fix(&self, id: &WorkId) -> Self {
        Self {
            linked: self.linked.apart(self.place_of(id), NAME),
            runner: Arc::clone(&self.runner),
            temps: self.temps.clone(),
            home: self.home.clone(),
            waits: RemoteWaits::default(),
            lost: Mutex::default(),
        }
    }

    fn fixes(&self) -> PathBuf {
        self.linked.data_dir().join(FIXES)
    }

    fn place_of(&self, WorkId(id): &WorkId) -> PathBuf {
        self.fixes().join(id.to_string())
    }
}

enum NotDropped {
    InUse,
    Disk(io::Error),
}

impl From<io::Error> for NotDropped {
    fn from(error: io::Error) -> Self {
        Self::Disk(error)
    }
}

/// Everything of a fix, unless somebody is still in there.
fn delete(place: &Path) -> Result<(), NotDropped> {
    if !place.try_exists()? {
        return Ok(());
    }
    if !quiet::is_quiet_within(place)? || quiet::has_visitor(place)? {
        return Err(NotDropped::InUse);
    }
    Ok(delete_folder(place)?)
}

/// `None` if the folder isn't one of ours.
fn id_of(name: &str) -> Option<WorkId> {
    let id = Uuid::try_parse(name).ok()?;
    (id.to_string() == name).then_some(WorkId(id))
}

#[async_trait]
impl FixFolders for GitFolders {
    fn of_fix(&self, id: &WorkId) -> Arc<dyn Folders> {
        Arc::new(self.at_fix(id))
    }

    async fn begin_fix(&self, fix: &WorkPlace, head: &Sha) -> Result<Start, Failure> {
        let head = commit_of(head)?;
        let folders = self.at_fix(&fix.id).linked.newest(&fix.repo).await?;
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
        // It takes the folder that is there.
        let made = folders.adopt(&fix.branch).await.map_err(failed)?;
        let start = untouched_since(&folders, &made.folder, &head).await?;
        start.ok_or_else(|| question(HAS_BEGUN))
    }

    async fn drop_fix(&self, id: &WorkId) -> Result<(), Failure> {
        let place = self.place_of(id);
        let dropped = on_disk(move || delete(&place)).await;
        let dropped = dropped.map_err(|why| Failure {
            why: without_stop(&why),
            again: true,
        })?;
        dropped.map_err(|why| match why {
            NotDropped::InUse => Failure {
                why: "The agent of this fix still runs, or a terminal is open in its folder. \
                      Close it first"
                    .into(),
                again: true,
            },
            NotDropped::Disk(error) => Failure {
                why: format!("The files of the fix can't be deleted: {error}"),
                again: true,
            },
        })
    }

    async fn keep_fixes(&self, known: &[WorkId]) {
        let fixes = self.fixes();
        let known = known.to_vec();
        let cleaned = on_disk(move || {
            for entry in fs::read_dir(fixes).into_iter().flatten().flatten() {
                let id = entry.file_name().to_str().and_then(id_of);
                let is_left = id.is_some_and(|id| !known.contains(&id));
                // The next start tries again.
                if is_left && let Err(NotDropped::Disk(error)) = delete(&entry.path()) {
                    tracing::warn!("could not delete an old fix: {}", error.kind());
                }
            }
        });
        if let Err(why) = cleaned.await {
            tracing::warn!("still deleting old fixes: {why}");
        }
    }
}
