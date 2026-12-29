//! Deletes for good what was put aside, once the user has seen what is gone with it.

use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::error::{GitError, Taken};
use super::files::{on_disk, rename_now};
use super::only_there::OnlyThere;
use super::trash::{Trashed, delete_all, is_work_folder};
use super::walk::{Entry, Place};
use super::work_folder::WorkFolders;

/// What would be gone with an entry, at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    pub only: OnlyThere,
    /// Another one for another entry, and as soon as anything changes in this one.
    pub mark: String,
}

/// What came of the wish to delete an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GivenUp {
    /// Nothing was touched, and the user has to agree to this first.
    Asks(Loss),
    /// It is no longer in any list. If not all of it could be deleted, `rest` is where the rest
    /// is, and the next start of the program tries again.
    Deleted { rest: Option<PathBuf> },
}

impl WorkFolders {
    /// Deletes an entry of [`WorkFolders::only_there`] at once, if `agreed` is the mark of what
    /// it has now. It is an error if any part can't be read, or if something else is mounted
    /// in it, and then all of it stays.
    pub async fn give_up(
        &self,
        trashed: &Trashed,
        agreed: Option<&str>,
    ) -> Result<GivenUp, GitError> {
        let _lock = self.lock(&trashed.branch).await?;
        let folder = self.folder_of(&trashed.branch);
        if trashed.path == self.agent_of(&trashed.branch) {
            let path = folder.path().to_path_buf();
            // Then an agent uses it again.
            if on_disk(move || is_work_folder(&path)).await? {
                return Err(Taken::WorkFolder(folder).into());
            }
        }
        let (loss, seen) = self.loss(trashed).await?;
        if agreed != Some(&loss.mark) {
            return Ok(GivenUp::Asks(loss));
        }
        let gone = self.store.scratch.name();
        let (from, to) = (trashed.path.clone(), gone.clone());
        // Git has looked for a while, and somebody can have saved something meanwhile. Nothing
        // comes between this look and the move.
        let is_moved = on_disk(move || {
            let is_same = changes(&from)? == seen;
            if is_same {
                rename_now(&from, &to)?;
            }
            Ok(is_same)
        });
        if !is_moved.await? {
            return Ok(GivenUp::Asks(self.loss(trashed).await?.0));
        }
        let rest = delete_all(gone).await;
        Ok(GivenUp::Deleted { rest })
    }

    /// Together with the changes in it, as they were before anybody looked.
    async fn loss(&self, trashed: &Trashed) -> Result<(Loss, Vec<u8>), GitError> {
        let path = trashed.path.clone();
        // What changes while this looks has to change the mark, so the times come first.
        let changes = on_disk(move || changes(&path)).await;
        // Git can say better what is wrong, but it doesn't notice a mount.
        if let Err(error @ GitError::Mounted(_)) = changes {
            return Err(error);
        }
        let only = self.only_there(trashed).await?;
        let changes = changes?;
        let mark = mark(&trashed.path, &changes, &only);
        Ok((Loss { only, mark }, changes))
    }
}

/// The times of the last change of any kind, of all files however deep they are. If they come in
/// another order, the user is only asked again.
fn changes(folder: &Path) -> Result<Vec<u8>, GitError> {
    let mut all = Sha256::new();
    let mut add = |entry: &Entry| {
        let changed = entry.changed.map(jiff::Timestamp::as_nanosecond);
        all.update(changed.unwrap_or_default().to_le_bytes());
        false
    };
    let looked = Place::open(folder).and_then(|place| place.has_any(&mut add));
    looked.map_err(|error| GitError::file(folder, &error))?;
    Ok(all.finalize().to_vec())
}

fn mark(path: &Path, changes: &[u8], only: &OnlyThere) -> String {
    let mut all = Sha256::new();
    let only = format!("{only:?}");
    for part in [path.as_os_str().as_bytes(), changes, only.as_bytes()] {
        all.update(part.len().to_le_bytes());
        all.update(part);
    }
    let bytes = all.finalize();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
