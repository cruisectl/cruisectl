//! Deletes for good what was put aside, once the user has seen what is gone with it.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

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
        let files = on_disk(move || {
            let files = Place::open(&path).and_then(Files::of);
            files.map_err(|error| GitError::file(&path, &error))
        });
        let files = files.await;
        let only = self.only_there(trashed).await?;
        let mark = mark(&trashed.path, &files?, &only);
        Ok(Loss { only, mark })
    }
}

/// All files of an entry, however deep they are.
#[derive(Default)]
struct Files {
    count: u64,
    /// In bytes.
    size: u64,
    /// The time of the last change of any kind.
    newest: Option<i128>,
}

impl Files {
    fn of(place: Place) -> std::io::Result<Self> {
        let mut all = Self::default();
        place.has_any(&mut |entry: &Entry| {
            let changed = entry.changed.map(jiff::Timestamp::as_nanosecond);
            all.count += 1;
            all.size = all.size.wrapping_add(entry.size);
            all.newest = all.newest.max(changed);
            false
        })?;
        Ok(all)
    }
}

fn mark(path: &Path, files: &Files, only: &OnlyThere) -> String {
    let mut all = Sha256::new();
    let mut add = |part: &[u8]| {
        all.update(part.len().to_le_bytes());
        all.update(part);
    };
    add(path.as_os_str().as_bytes());
    for number in [files.count, files.size] {
        add(&number.to_le_bytes());
    }
    add(&files.newest.unwrap_or_default().to_le_bytes());
    let ids = only.own.iter().map(|commit| &commit.id);
    let ids: Vec<_> = ids
        .chain(only.agent.ids())
        .map(ToString::to_string)
        .collect();
    let staged: Vec<_> = only
        .agent
        .staged
        .iter()
        .map(|file| file.path.clone())
        .collect();
    let open = only.files.clone().unwrap_or_default();
    let has_files = [only.files.is_some().into()];
    add(&has_files);
    let lists: [&[PathBuf]; 6] = [
        &staged,
        &open.changed,
        &open.new,
        &open.ignored,
        &only.repos,
        &only.too_deep,
    ];
    let ids: Vec<&OsStr> = ids.iter().map(OsStr::new).collect();
    let names = lists.map(|list| list.iter().map(|path| path.as_os_str()).collect());
    for list in std::iter::once(ids).chain(names) {
        add(&list.len().to_le_bytes());
        for name in list {
            add(name.as_bytes());
        }
    }
    let bytes = all.finalize();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
