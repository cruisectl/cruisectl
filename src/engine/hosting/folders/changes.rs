//! What a work folder has changed, as the window shows the changes of a pull request.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use tokio::task::spawn_blocking;

use super::beside::Beside;
use super::failure::without_work;
use super::put_aside::{paths, shown};
use super::{GitFolders, failed, main_of, sha};
use crate::domain::folder_changes::FolderChanges;
use crate::domain::{ChangeBody, ChangeKind, Changes, FileChange, Sha};
use crate::engine::works::{Failure, compared};
use crate::git::{ChangesNow, FileKind, FilePair, FileSide, RepoName, Text};
use crate::github::{RowRoom, patch};

/// As many as GitHub lists of a pull request.
const MOST_FILES: usize = 3000;
/// For all files together. After that, the changes are found in larger pieces.
const LONGEST_COMPARE: Duration = Duration::from_secs(5);

/// How the work folder is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderPlace {
    Branch(String),
    Path(PathBuf),
}

#[async_trait]
pub trait ChangedFolders: Send + Sync {
    /// What it has changed since its branch began, committed or not. `None` if there is no
    /// such folder. It changes nothing, so an agent can work there.
    async fn changes_in(
        &self,
        repo: &str,
        place: &FolderPlace,
    ) -> Result<Option<FolderChanges>, Failure>;
}

#[async_trait]
impl ChangedFolders for GitFolders {
    async fn changes_in(
        &self,
        repo: &str,
        place: &FolderPlace,
    ) -> Result<Option<FolderChanges>, Failure> {
        let name = RepoName::parse(repo).map_err(failed)?;
        // Nothing is loaded only for a look.
        if !self.linked.has_store(&name).await? {
            return Ok(None);
        }
        let folders = self.linked.folders(repo).await?;
        let folder = match place {
            FolderPlace::Branch(branch) => folders.find(branch).await.map_err(failed)?,
            FolderPlace::Path(path) => {
                let mut all = folders.list().await.map_err(failed)?.into_iter();
                all.find(|folder| folder.path() == path)
            }
        };
        let Some(folder) = folder else {
            return Ok(None);
        };
        let main = main_of(&folders).await?;
        let now = folders.changes_now(&folder, &main).await.map_err(failed)?;
        let (from, left_out) = (sha(&now.from), paths(&now.left_out));
        let changes = spawn_blocking(move || changes_of(&now)).await;
        Ok(Some(FolderChanges {
            repo: repo.into(),
            branch: folder.branch().into(),
            from,
            changes: changes.map_err(|_| Failure {
                why: "The changes could not be compared. Please report this".into(),
                again: true,
            })?,
            left_out,
        }))
    }
}

/// Runs on the thread of the work folders.
#[async_trait]
impl ChangedFolders for Beside<GitFolders> {
    async fn changes_in(
        &self,
        repo: &str,
        place: &FolderPlace,
    ) -> Result<Option<FolderChanges>, Failure> {
        let (repo, place) = (repo.to_string(), place.clone());
        self.run(|inner| async move { inner.changes_in(&repo, &place).await })
            .await
            .map_err(without_work)
    }
}

pub(super) fn changes_of(now: &ChangesNow) -> Changes {
    let end = Instant::now() + LONGEST_COMPARE;
    let mut room = RowRoom::default();
    let is_cut = now.changes.len() > MOST_FILES;
    let files = now.changes.iter().take(MOST_FILES);
    Changes {
        head: Sha(now.files.to_string()),
        files: files
            .filter_map(|pair| change(pair, &mut room, end))
            .collect(),
        is_cut,
    }
}

fn change(pair: &FilePair, room: &mut RowRoom, end: Instant) -> Option<FileChange> {
    let (was, now) = (pair.was.as_ref(), pair.now.as_ref());
    let old_path = was.zip(now).filter(|(was, now)| was.path != now.path);
    let old_path = old_path.map(|(was, _)| &was.path);
    let kind = match (was, now) {
        (None, _) => ChangeKind::Added,
        (_, None) => ChangeKind::Removed,
        _ if old_path.is_some() => ChangeKind::Renamed,
        (Some(was), Some(now)) if was.id == now.id => ChangeKind::Other,
        _ => ChangeKind::Modified,
    };
    let (body, added, removed) = body(was, now, room, end);
    let path = &now.or(was)?.path;
    Some(FileChange {
        path: shown(path),
        has_odd_path: is_odd(path),
        old_path: old_path.map(|path| shown(path)),
        has_odd_old_path: old_path.is_some_and(|path| is_odd(path)),
        kind,
        added,
        removed,
        body,
    })
}

/// Whether the shown path is another one, so that it could name another file.
fn is_odd(path: &Path) -> bool {
    path.to_str() != Some(&shown(path))
}

/// With how many lines came and went.
fn body(
    was: Option<&FileSide>,
    now: Option<&FileSide>,
    room: &mut RowRoom,
    end: Instant,
) -> (ChangeBody, u32, u32) {
    let sides = [was, now].map(|side| side.map_or(Ok(String::new()), lines_of));
    let [was_text, now_text] = match sides {
        [Ok(was), Ok(now)] => [was, now],
        [Err(why), _] | [_, Err(why)] => return (why, 0, 0),
    };
    if was_text == now_text {
        let body = match (was, now) {
            (Some(was), Some(now)) if was.path != now.path => ChangeBody::OnlyRenamed,
            (Some(_), Some(_)) => ChangeBody::NoPatch,
            _ => ChangeBody::Rows(Vec::new()),
        };
        return (body, 0, 0);
    }
    let text = compared(&was_text, &now_text, end);
    let count = |mark| {
        let lines = text.split('\n').filter(|line| line.starts_with(mark));
        u32::try_from(lines.count()).unwrap_or(u32::MAX)
    };
    let body = match patch(&text) {
        Ok(hunks) if room.takes(&hunks) => ChangeBody::Rows(hunks),
        Ok(_) => ChangeBody::TooLarge,
        Err(why) => {
            tracing::warn!("the changes of a file in a work folder make no sense: {why}");
            ChangeBody::Unreadable
        }
    };
    (body, count('+'), count('-'))
}

/// Or what is said instead.
fn lines_of(side: &FileSide) -> Result<String, ChangeBody> {
    match (&side.text, side.kind) {
        (_, FileKind::Submodule) => Ok(format!("Subproject commit {}\n", side.id)),
        (Text::Whole(text), _) => Ok(text.clone()),
        (Text::NotText, _) => Err(ChangeBody::Binary),
        (Text::NotRead, _) => Err(ChangeBody::TooLarge),
    }
}
