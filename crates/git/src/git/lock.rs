//! Locks between commands of ours, also those of another process.
//!
//! The system drops such a lock when its process ends, however it ends.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::time::sleep;

use super::error::GitError;

const PAUSE: Duration = Duration::from_millis(50);

/// Held until the last copy is gone.
#[derive(Debug)]
pub(super) struct Lock {
    file: File,
}

impl Lock {
    pub async fn wait(path: PathBuf, patience: Duration) -> Result<Arc<Self>, GitError> {
        let start = Instant::now();
        loop {
            if let Some(lock) = Self::try_take(&path)? {
                return Ok(Arc::new(lock));
            }
            if start.elapsed() > patience {
                return Err(GitError::AlreadyWorking);
            }
            sleep(PAUSE).await;
        }
    }

    /// `None` if someone else has it. The file stays, or two could have a lock
    /// on two files with the same name.
    pub fn try_take(path: &Path) -> Result<Option<Self>, GitError> {
        let mut options = OpenOptions::new();
        let options = options.write(true).create(true).truncate(false);
        let file = options.open(path);
        let file = file.map_err(|error| GitError::file(path, &error))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(GitError::file(path, &error)),
        }
    }
}

/// To close the file isn't enough. A program that another thread starts at that moment has it
/// open for an instant too, and the next one would still find the lock taken.
impl Drop for Lock {
    fn drop(&mut self) {
        // If that fails, the lock ends with the last one that has the file open.
        let _ = self.file.unlock();
    }
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use super::*;

    /// Each program that another thread starts at that moment has all open files for an
    /// instant. Here it keeps one.
    #[test]
    fn a_lock_is_free_at_once_although_a_program_still_has_its_file() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("branch.lock");
        let lock = Lock::try_take(&path).expect("a lock").expect("free");
        let copy = lock.file.try_clone().expect("another handle");
        let mut program = Command::new("sleep");
        let program = program.arg("100").stdin(Stdio::from(copy)).spawn();
        let mut program = program.expect("sleep");
        let is_taken = || Lock::try_take(&path).expect("a look").is_none();

        let before = is_taken();
        drop(lock);
        let after = is_taken();

        program.kill().expect("ends");
        program.wait().expect("ended");
        assert_eq!((before, after), (true, false));
    }
}
