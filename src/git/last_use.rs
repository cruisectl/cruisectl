//! When somebody last did something in a work folder.

use std::io::ErrorKind;
use std::path::Path;

use jiff::Timestamp;

use super::error::GitError;
use super::files::on_disk;
use super::walk::{Entry, Place};
use super::work_folder::{WorkFolder, WorkFolders};

impl WorkFolders {
    /// The last change of any kind, also of files that Git ignores and in the Git folder, where
    /// Git leaves something with each commit, checkout or fetch. Our own looks don't. A move of
    /// the folder counts too. It is an error if anything can't be read.
    pub async fn last_use(&self, folder: &WorkFolder) -> Result<Timestamp, GitError> {
        let path = folder.path().to_path_buf();
        on_disk(move || newest_in(&path).map_err(|error| GitError::file(&path, &error))).await
    }
}

fn newest_in(folder: &Path) -> std::io::Result<Timestamp> {
    // The folder itself changes with a move.
    let above = Place::open(folder.parent().unwrap_or(Path::new("/")))?;
    let name = folder.file_name().ok_or(ErrorKind::InvalidInput)?;
    let own = above.entry(Path::new(name))?.changed;
    let mut newest = own.ok_or(ErrorKind::InvalidData)?;
    let mut is_unknown = |entry: &Entry| {
        newest = entry.changed.map_or(newest, |changed| newest.max(changed));
        entry.changed.is_none()
    };
    if Place::open(folder)?.has_any(&mut is_unknown)? {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(newest)
}
