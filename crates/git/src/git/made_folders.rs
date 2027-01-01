//! Whether what a setup has made is still as it was then. Files of the user can come into such a
//! folder later, for example a local database.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::error::GitError;
use super::files::on_disk;
use super::walk::{Entry, Place};
use super::work_folder::WorkFolder;

/// Stands for all that is in a folder, by its path.
pub(super) type Marks = BTreeMap<String, String>;

/// A folder that can't be read all through has none, and neither has one that is gone.
pub(super) async fn marks_of(
    folder: &WorkFolder,
    paths: impl IntoIterator<Item = String>,
) -> Result<Marks, GitError> {
    let (root, paths) = (folder.path().to_path_buf(), Vec::from_iter(paths));
    on_disk(move || {
        let with_mark = |path: String| {
            let mark = mark_of(&root, Path::new(&path)).ok()?;
            Some((path, mark))
        };
        Ok(paths.into_iter().filter_map(with_mark).collect())
    })
    .await
}

/// Made of the time of the last change of any kind, for all that is there. Nobody can set that
/// time, and whatever is deleted changes the one of its folder.
fn mark_of(root: &Path, path: &Path) -> io::Result<String> {
    let place = Place::open(root)?;
    let mut all: Vec<(PathBuf, Option<i128>)> = Vec::new();
    let mut add = |entry: &Entry| {
        let changed = entry.changed.map(jiff::Timestamp::as_nanosecond);
        all.push((entry.path.clone(), changed));
        false
    };
    add(&place.entry(path)?);
    place.below(path)?.has_any(&mut add)?;
    // The system can name them in another order.
    all.sort();
    let mut mark = Sha256::new();
    for (path, changed) in all {
        let path = path.as_os_str().as_bytes();
        mark.update(path.len().to_le_bytes());
        mark.update(path);
        mark.update(changed.ok_or(ErrorKind::InvalidData)?.to_le_bytes());
    }
    let bytes = mark.finalize();
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}
