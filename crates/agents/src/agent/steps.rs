//! The homes of steps. Each has its own one, with a key or a copy of the login in it, and it is
//! gone after the step.

use std::fs::{self, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::copy::{delete, lock_file, note_left};
use super::home::Folders;
use crate::paths::create_private_dir;
use crate::pty::HomeLock;

/// The home in the folder of a step. What an agent can't change lies beside it.
pub(super) const HOME: &str = "home";
/// An agent can put more beside its conversation, but nobody waits for that.
const MOST_FILES: usize = 10_000;

/// Makes the folder of a new step, with an empty home in it. As long as somebody has the
/// lock of it, nobody else touches it. The one of `folders` has to be held.
pub(super) fn begin(folders: &Folders) -> io::Result<(PathBuf, HomeLock)> {
    let folder = folders.steps.join(Uuid::new_v4().to_string());
    create_private_dir(&folder.join(HOME))?;
    let lock = lock_file(&folder)?;
    lock.try_lock()
        .map_err(|_| io::Error::other("a new folder is locked"))?;
    Ok((folder, HomeLock::new(lock)))
}

/// Deletes the homes of steps that nobody ended, such as after a crash. They have a login.
pub(super) fn tidy_up(folders: &Folders) -> io::Result<()> {
    let _all = folders.lock()?;
    tidy(folders)
}

/// The lock has to be held. What can't be deleted holds nobody up, and is tried again.
pub(super) fn tidy(folders: &Folders) -> io::Result<()> {
    for entry in folders.steps.read_dir()? {
        let folder = entry?.path();
        match is_running(&folder) {
            Ok(true) => {}
            Ok(false) => delete_left(folders, &folder),
            Err(error) => {
                tracing::warn!("could not look at the home of a step: {}", error.kind());
            }
        }
    }
    Ok(())
}

fn delete_left(folders: &Folders, folder: &Path) {
    match note_left(folders, folder) {
        Ok(()) => delete(folder),
        // Nobody else knows what its agent had.
        Err(error) => tracing::warn!("could not note the login of a step: {}", error.kind()),
    }
}

fn is_running(folder: &Path) -> io::Result<bool> {
    if !folder.symlink_metadata()?.is_dir() {
        return Ok(false);
    }
    match lock_file(folder)?.try_lock() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// The first file whose name ends like this, so many folders below this one.
pub(super) fn find(folder: &Path, end: &str, depth: usize) -> Option<PathBuf> {
    find_in(folder, end, depth, &mut { MOST_FILES })
}

fn find_in(folder: &Path, end: &str, depth: usize, left: &mut usize) -> Option<PathBuf> {
    for entry in fs::read_dir(folder).ok()?.flatten() {
        if *left == 0 {
            return None;
        }
        *left -= 1;
        // This doesn't follow links.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        if depth == 0 && kind.is_file() && name.to_string_lossy().ends_with(end) {
            return Some(entry.path());
        }
        if depth > 0
            && kind.is_dir()
            && let Some(file) = find_in(&entry.path(), end, depth - 1, left)
        {
            return Some(file);
        }
    }
    None
}
