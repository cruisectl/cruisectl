//! What a work folder has changed, as the window shows the changes of a pull request.

use std::mem;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use tokio::task::spawn_blocking;

use super::beside::Beside;
use super::failure::{question, without_work};
use super::put_aside::{MOVED, first_of, shown};
use super::{GitFolders, failed, main_of, sha};
use crate::agent::LoginValues;
use crate::domain::folder_changes::{FolderChanges, LeftOutFile, WhyLeftOut};
use crate::domain::put_aside::FirstOf;
use crate::domain::work::WorkId;
use crate::domain::{ChangeBody, ChangeKind, Changes, FileChange, Sha};
use crate::engine::works::{Failure, compared};
use crate::git::{ChangesNow, FileKind, FilePair, FileSide, MOST_CHANGED, RepoName, Text};
use crate::github::{RowRoom, patch};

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
    /// such folder. It changes nothing and asks no remote, so an agent can work there.
    ///
    /// `agents` are those that can have worked there. Nobody gets to see their logins.
    async fn changes_in(
        &self,
        repo: &str,
        place: &FolderPlace,
        agents: &[WorkId],
    ) -> Result<Option<FolderChanges>, Failure>;
}

#[async_trait]
impl ChangedFolders for GitFolders {
    async fn changes_in(
        &self,
        repo: &str,
        place: &FolderPlace,
        agents: &[WorkId],
    ) -> Result<Option<FolderChanges>, Failure> {
        // Nothing is loaded only for a look.
        let Some(folders) = self.linked.existing_with_main(repo).await? else {
            let name = RepoName::parse(repo).map_err(failed)?;
            let has_store = self.linked.has_store(&name).await?;
            return if has_store {
                Err(question(MOVED))
            } else {
                Ok(None)
            };
        };
        let folder = match place {
            FolderPlace::Branch(branch) => folders.find(branch).await,
            FolderPlace::Path(path) => folders.at(path).await,
        };
        let Some(folder) = folder.map_err(failed)? else {
            return Ok(None);
        };
        let main = main_of(&folders).await?;
        let now = folders.changes_now(&folder, &main).await.map_err(failed);
        // After the files, or an agent could have got a new one meanwhile.
        let logins = self.logins_of_agents(agents).await?;
        let now = now.map_err(|failure| without_login(failure, &logins))?;
        let from = sha(&now.from);
        let changes = spawn_blocking(move || {
            let (now, left_out) = without_logins(now, &logins);
            (changes_of(&now), left_out)
        });
        let changes = changes.await;
        let (changes, left_out) = changes.map_err(|_| Failure {
            why: "The changes could not be compared. Please report this".into(),
            again: true,
        })?;
        Ok(Some(FolderChanges {
            repo: repo.into(),
            branch: folder.branch().into(),
            from,
            changes,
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
        agents: &[WorkId],
    ) -> Result<Option<FolderChanges>, Failure> {
        let (repo, place, agents) = (repo.to_string(), place.clone(), agents.to_vec());
        self.run(|inner| async move { inner.changes_in(&repo, &place, &agents).await })
            .await
            .map_err(without_work)
    }
}

/// An error can name a file, and the name can have one of these logins.
fn without_login(failure: Failure, logins: &LoginValues) -> Failure {
    if logins.are_in_words(&failure.why) {
        let why = "The changes can't be read, and the name of a file or folder there has your \
                   login for agents in it. Give it another name, then look again";
        return question(why);
    }
    failure
}

/// Takes out all that has one of these logins, and says what else was left out.
fn without_logins(mut now: ChangesNow, logins: &LoginValues) -> (ChangesNow, FirstOf<LeftOutFile>) {
    let is_in_name = |path: &Path| {
        logins.are_in(path.as_os_str().as_bytes()) || logins.are_in_words(&path.to_string_lossy())
    };
    let is_in = |side: &FileSide| {
        let is_in_text = matches!(&side.text, Text::Whole(text) if logins.are_in_words(text));
        is_in_text || is_in_name(&side.path)
    };
    let mut left_out = mem::take(&mut now.left_out);
    now.changes.retain(|pair| {
        let sides: Vec<_> = [&pair.now, &pair.was].into_iter().flatten().collect();
        let has_login = sides.iter().any(|side| is_in(side));
        if let Some(side) = sides.first().filter(|_| has_login) {
            left_out.insert(side.path.clone(), WhyLeftOut::AgentLogin);
        }
        !has_login
    });
    let left_out: Vec<_> = left_out.into_iter().collect();
    let left_out = first_of(&left_out, |(path, why)| {
        let is_secret = is_in_name(path);
        LeftOutFile {
            path: (!is_secret).then(|| shown(path)),
            why: if is_secret {
                WhyLeftOut::AgentLogin
            } else {
                *why
            },
        }
    });
    (now, left_out)
}

pub(super) fn changes_of(now: &ChangesNow) -> Changes {
    let end = Instant::now() + LONGEST_COMPARE;
    let mut room = RowRoom::default();
    let is_cut = now.changes.len() > MOST_CHANGED;
    let files = now.changes.iter().take(MOST_CHANGED);
    Changes {
        head: Sha::of_files(now.files.as_str()),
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
