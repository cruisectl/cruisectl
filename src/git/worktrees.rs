//! Which commits the folders of the user are at.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::call::{Call, Settings};
use super::error::GitError;
use super::program::Git;
use super::repo::{Commit, shared_folder};

/// Somebody waits for the answer.
const LIMIT: Duration = Duration::from_secs(5);

impl Git {
    /// The folders of the repo that the user works in, each with its commit. One without a
    /// commit is left out. The files can have other changes.
    pub async fn worktrees(&self, path: &Path) -> Result<Vec<(PathBuf, Commit)>, GitError> {
        let mut folder = OsString::from("--git-dir=");
        folder.push(shared_folder(path).await?);
        let words = ["worktree", "list", "--porcelain"].map(OsStr::new);
        let words = [folder.as_os_str()].into_iter().chain(words);
        let call = Call::new(Settings::Ours, words).within(LIMIT);
        Ok(read(&self.ask(&call).await?))
    }
}

/// Each folder begins with its path, and its commit follows.
fn read(list: &[u8]) -> Vec<(PathBuf, Commit)> {
    let mut found = Vec::new();
    let mut folder = None;
    for line in list.split(|byte| *byte == b'\n') {
        if let Some(path) = line.strip_prefix(b"worktree ") {
            folder = Some(PathBuf::from(OsStr::from_bytes(path)));
        } else if let Some(id) = line.strip_prefix(b"HEAD ") {
            let commit = std::str::from_utf8(id).ok().and_then(Commit::parse);
            found.extend(folder.take().zip(commit));
        }
    }
    found
}
