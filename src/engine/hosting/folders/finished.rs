//! Puts work folders away whose pull request was merged a while ago.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use super::beside::Beside;
use super::failure::{failed, question, without_work};
use super::put_aside::{check_folder, shown};
use super::{GitFolders, commit_of, folder_on, look_at_programs, quiet, without_stop};
use crate::domain::Sha;
use crate::engine::create::on_disk;
use crate::engine::works::Failure;
use crate::git::{Agreed, Commit, Head, Kept, Merged, WorkFolder, WorkFolders};

/// How long nobody has done anything there. Somebody may still look something up after a merge.
pub(in crate::engine::hosting) const REST: SignedDuration = SignedDuration::from_hours(7 * 24);

/// A work folder that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeFolder {
    /// As the settings call it.
    pub repo: String,
    pub branch: String,
}

/// The work folders of stories that are done.
#[async_trait]
pub trait FinishedFolders: Send + Sync {
    /// Those of all repos in the settings. It asks no remote.
    async fn made(&self) -> Result<Vec<MadeFolder>, Failure>;

    /// Moves one to the trash, and says where it is now. `merged` is the newest commit of its
    /// pull request, as GitHub has merged it.
    ///
    /// Fails if anything is only there, if somebody uses it or has used it lately, or if that
    /// isn't known. Then nothing has changed. Nobody else may work on its branch meanwhile.
    async fn put_away(
        &self,
        folder: &MadeFolder,
        merged: &Sha,
        now: Timestamp,
    ) -> Result<PathBuf, Failure>;
}

#[async_trait]
impl FinishedFolders for GitFolders {
    async fn made(&self) -> Result<Vec<MadeFolder>, Failure> {
        let mut made = Vec::new();
        for (repo, folders) in self.linked.all_existing().await? {
            // Git data that nobody can read says nothing about the other repos.
            match folders.list().await {
                Ok(list) => made.extend(list.iter().map(|folder| MadeFolder {
                    repo: repo.clone(),
                    branch: folder.branch().into(),
                })),
                Err(error) => tracing::warn!("could not list the work folders of a repo: {error}"),
            }
        }
        Ok(made)
    }

    async fn put_away(
        &self,
        MadeFolder { repo, branch }: &MadeFolder,
        merged: &Sha,
        now: Timestamp,
    ) -> Result<PathBuf, Failure> {
        let folders = self.with_git_data(repo).await?;
        let folder = folder_on(&folders, branch).await?;
        check_rest(&folder, now).await?;
        let head = commit_of(merged)?;
        // Others can have added something to the pull request that isn't here yet.
        folders.store().fetch().await.map_err(failed)?;
        check_all_merged(&folders, &folder, &head).await?;
        check_folder(&folder).await?;
        if look_at_programs(folder.path(), quiet::has_visitor).await? {
            return Err(question(format!(
                "A terminal or another program is still open in {}",
                shown(folder.path())
            )));
        }
        // Without the settings, the copies of the user's files count as files of their own.
        let settings = self.linked.settings_for(repo).await.ok();
        let agreed = Agreed {
            originals: settings.map(|(_, repo)| repo.path),
            ..Agreed::default()
        };
        let removed = folders
            .remove(&folder, &agreed, Some(&Merged { head }))
            .await;
        removed.map(|trashed| trashed.path).map_err(kept)
    }
}

/// Fails if anything came into the folder or left it lately, or if the folder itself was put
/// there: then somebody wants to have it.
async fn check_rest(folder: &WorkFolder, now: Timestamp) -> Result<(), Failure> {
    let path = folder.path().to_path_buf();
    let unknown = |why: String| Failure { why, again: true };
    let changed = on_disk(move || changed_at(&path)).await;
    let changed = changed.map_err(|why| unknown(without_stop(&why)))?;
    let changed = changed.map_err(|error| {
        let path = shown(folder.path());
        unknown(format!("{path} can't be read: {error}"))
    })?;
    if now.duration_since(changed) >= REST {
        return Ok(());
    }
    Err(question("Something has changed in it lately"))
}

/// Unlike the usual time, nobody can set this one, and it changes with a move too.
fn changed_at(folder: &Path) -> io::Result<Timestamp> {
    let about = fs::symlink_metadata(folder)?;
    let part = i32::try_from(about.ctime_nsec()).unwrap_or(0);
    Timestamp::new(about.ctime(), part).map_err(io::Error::other)
}

/// Fails if the branch has anything that the pull request didn't have, also if that is at the
/// remote: somebody goes on there.
async fn check_all_merged(
    folders: &WorkFolders,
    folder: &WorkFolder,
    merged: &Commit,
) -> Result<(), Failure> {
    let state = folders.state(folder, Some(merged)).await.map_err(failed)?;
    if state.head != Head::Branch(folder.branch().into()) {
        return Err(question("Another branch or commit is checked out there"));
    }
    match state.ahead {
        Some(0) => Ok(()),
        Some(_) => Err(question("It has commits that the pull request didn't have")),
        None => Err(question("Nobody knows here which commits were merged")),
    }
}

fn kept(kept: Kept) -> Failure {
    match kept {
        Kept::Busy(busy) => failed(busy.into()),
        Kept::Unknown(error) => failed(error),
        kept => question(without_stop(&kept.to_string())),
    }
}

/// Runs on the thread of the work folders.
#[async_trait]
impl FinishedFolders for Beside<GitFolders> {
    async fn made(&self) -> Result<Vec<MadeFolder>, Failure> {
        self.run(|inner| async move { inner.made().await })
            .await
            .map_err(without_work)
    }

    async fn put_away(
        &self,
        folder: &MadeFolder,
        merged: &Sha,
        now: Timestamp,
    ) -> Result<PathBuf, Failure> {
        let (folder, merged) = (folder.clone(), merged.clone());
        self.run(|inner| async move { inner.put_away(&folder, &merged, now).await })
            .await
            .map_err(without_work)
    }
}
