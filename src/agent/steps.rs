//! The homes of steps whose program gets a key. Each has its own one, with the key in it,
//! and it is gone after the step.

use std::fs::TryLockError;
use std::io;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::copy::{delete, lock_file};
use super::home::Folders;
use crate::paths::create_private_dir;
use crate::pty::HomeLock;

/// The home in the folder of a step. What an agent can't change lies beside it.
pub(super) const HOME: &str = "home";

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

/// Deletes the homes of steps that nobody ended, such as after a crash. They have a key.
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
            Ok(false) => delete(&folder),
            Err(error) => {
                tracing::warn!("could not look at the home of a step: {}", error.kind());
            }
        }
    }
    Ok(())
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
