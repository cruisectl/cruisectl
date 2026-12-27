//! Which commits the folders of the user are at.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::call::{Call, Settings};
use super::error::GitError;
use super::files::on_disk;
use super::program::Git;
use super::repo::{Commit, path_in_folder, shared_folder};

/// Somebody waits for the answer.
const LIMIT: Duration = Duration::from_secs(5);

impl Git {
    /// The folders of the repo that the user works in, each with its commit. One without a
    /// commit is left out. The files can have other changes.
    pub async fn worktrees(&self, path: &Path) -> Result<Vec<(PathBuf, Commit)>, GitError> {
        let mut folder = OsString::from("--git-dir=");
        let shared = shared_folder(path).await?;
        folder.push(&shared);
        let words = ["worktree", "list", "--porcelain"].map(OsStr::new);
        let words = [folder.as_os_str()].into_iter().chain(words);
        let call = Call::new(Settings::Ours, words).within(LIMIT);
        let found = read(&self.ask(&call).await?);
        let path = path.to_path_buf();
        on_disk(move || Ok(with_files(found, &path, &shared))).await
    }
}

/// Only those that are there and have files. If the Git folder is elsewhere, as in a
/// submodule, Git names that one instead of the folder at `path`.
fn with_files(found: Vec<(PathBuf, Commit)>, path: &Path, shared: &Path) -> Vec<(PathBuf, Commit)> {
    let elsewhere = path_in_folder(&path.join(".git")).ok().flatten();
    let elsewhere = elsewhere.and_then(|folder| folder.canonicalize().ok());
    let is_elsewhere = elsewhere.is_some_and(|folder| folder == shared);
    let found = found.into_iter().map(|(folder, commit)| {
        let is_git = is_elsewhere && folder == shared;
        (if is_git { path.into() } else { folder }, commit)
    });
    found
        .filter(|(folder, _)| folder.join(".git").exists())
        .collect()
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
