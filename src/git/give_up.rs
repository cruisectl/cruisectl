//! Deletes for good what was put aside, once the user has seen what is gone with it.

use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::error::{GitError, Taken};
use super::files::on_disk;
use super::only_there::OnlyThere;
use super::trash::Trashed;
use super::walk::{Entry, Place};
use super::work_folder::WorkFolders;

/// What would be gone with an entry, at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loss {
    pub only: OnlyThere,
    /// Another one for another entry, and as soon as anything changes in this one.
    pub mark: String,
}

impl WorkFolders {
    /// Deletes an entry of [`WorkFolders::only_there`] at once, if `agreed` is the mark of what
    /// it has now. Otherwise nothing is touched, and the result is what the user has to agree
    /// to. It is an error if any part can't be read, so what is damaged stays.
    pub async fn give_up(
        &self,
        trashed: &Trashed,
        agreed: Option<&str>,
    ) -> Result<Option<Loss>, GitError> {
        let _lock = self.lock(&trashed.branch).await?;
        let folder = self.folder_of(&trashed.branch);
        // Then an agent uses it again.
        if trashed.path == self.agent_of(&trashed.branch) && self.is_there(&folder).await? {
            return Err(Taken::WorkFolder(folder).into());
        }
        let loss = self.loss(trashed).await?;
        if agreed != Some(&loss.mark) {
            return Ok(Some(loss));
        }
        self.delete_soon(&trashed.path).await?;
        Ok(None)
    }

    async fn loss(&self, trashed: &Trashed) -> Result<Loss, GitError> {
        let path = trashed.path.clone();
        // What changes while this looks has to change the mark, so the times come first.
        let changes = on_disk(move || {
            let changes = Place::open(&path).and_then(changes);
            changes.map_err(|error| GitError::file(&path, &error))
        });
        let changes = changes.await;
        let only = self.only_there(trashed).await?;
        let mark = mark(&trashed.path, &changes?, &only);
        Ok(Loss { only, mark })
    }
}

/// The times of the last change of any kind, of all files however deep they are. If they come in
/// another order, the user is only asked again.
fn changes(place: Place) -> std::io::Result<Vec<u8>> {
    let mut all = Sha256::new();
    place.has_any(&mut |entry: &Entry| {
        let changed = entry.changed.map(jiff::Timestamp::as_nanosecond);
        all.update(changed.unwrap_or_default().to_le_bytes());
        false
    })?;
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
