//! Puts work folders away whose pull request was merged a while ago.

use std::path::PathBuf;

use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};

use super::beside::Beside;
use super::failure::{failed, question, without_work};
use super::put_aside::{check_folder, shown};
use super::{GitFolders, commit_of, folder_on, look_at_programs, quiet, without_stop};
use crate::domain::Sha;
use crate::engine::works::Failure;
use crate::git::{Agreed, Commit, Head, Kept, Merged, Trashed, WorkFolder, WorkFolders};

/// How long nobody has done anything there. Somebody may still look something up after a merge.
pub(in crate::engine::hosting) const REST: SignedDuration = SignedDuration::from_hours(7 * 24);

/// A work folder that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MadeFolder {
    /// As the settings call it.
    pub repo: String,
    pub branch: String,
    pub path: PathBuf,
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
                    path: folder.path().into(),
                })),
                Err(error) => tracing::warn!("could not list the work folders of a repo: {error}"),
            }
        }
        Ok(made)
    }

    async fn put_away(
        &self,
        MadeFolder { repo, branch, .. }: &MadeFolder,
        merged: &Sha,
        now: Timestamp,
    ) -> Result<PathBuf, Failure> {
        let folders = self.with_git_data(repo).await?;
        let folder = folder_on(&folders, branch).await?;
        check_rest(&folders, &folder, now).await?;
        let head = commit_of(merged)?;
        // Others can have added something to the pull request that isn't here yet.
        folders.store().fetch().await.map_err(failed)?;
        check_all_merged(&folders, &folder, &head).await?;
        check_folder(&folder).await?;
        // They hear it before the next agent starts there, and nobody looks for it in the trash.
        if folders.has_news_of_setup(&folder).await.map_err(failed)? {
            return Err(question(
                "The user may not know yet what a setup has changed there",
            ));
        }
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
            is_unasked: true,
            ..Agreed::default()
        };
        let removed = folders
            .remove(&folder, &agreed, Some(&Merged { head }))
            .await
            .map_err(kept)?;
        check_moved(&folders, &removed).await?;
        Ok(removed.path)
    }
}

/// Fails if anybody has done something in the folder lately, or if it was put there: then
/// somebody wants to have it.
async fn check_rest(
    folders: &WorkFolders,
    folder: &WorkFolder,
    now: Timestamp,
) -> Result<(), Failure> {
    let last = folders.last_use(folder).await.map_err(failed)?;
    if now.duration_since(last) >= REST {
        return Ok(());
    }
    Err(question("Something has changed in it lately"))
}

/// Somebody can have opened a terminal there while the remote was asked. It has moved along, and
/// goes back with the folder.
async fn check_moved(folders: &WorkFolders, trashed: &Trashed) -> Result<(), Failure> {
    let why = match look_at_programs(&trashed.path, quiet::has_visitor).await {
        Ok(false) => return Ok(()),
        Ok(true) => question("A terminal or another program was opened in it meanwhile"),
        Err(failure) => failure,
    };
    if let Err(error) = folders.restore(trashed).await {
        let (path, error) = (shown(&trashed.path), failed(error).why);
        tracing::warn!("could not put {path} back: {error}");
    }
    Err(why)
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
