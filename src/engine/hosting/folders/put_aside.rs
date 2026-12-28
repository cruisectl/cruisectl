//! What was put aside in all repos, for the user. It asks no remote and changes nothing.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use async_trait::async_trait;

use super::beside::Beside;
use super::failure::without_work;
use super::{GitFolders, failed, question, sha};
use crate::clean::{clean, cut_after};
use crate::domain::put_aside::{
    AsideCommit, AsideEntry, AsideFiles, AsideId, AsideKind, AsideList, FirstOf, OnlyAside,
    UnreadAside,
};
use crate::engine::create::on_disk;
use crate::engine::works::Failure;
use crate::git::{LostCommit, OnlyThere, TrashList, Trashed, UnreadTrash, WorkFolders};

/// Of each kind of thing in an entry. Nobody reads more, and a folder can have thousands.
const MOST: usize = 200;
/// Letters of a title or a path.
const LONGEST: usize = 300;
const KINDS: [AsideKind; 2] = [AsideKind::WorkFolder, AsideKind::AgentGit];
const GONE: &str = "It isn't there any more, so look at the list again";
const NOT_LINKED: &str = "Its repo has no remote any more, or its Git data is missing.";
const NO_FOLDER: &str = "It is no folder.";

/// What was put aside, for as long as it is there.
#[async_trait]
pub trait AsideFolders: Send + Sync {
    /// All of it, also what nobody can read. No story is known here.
    async fn put_aside(&self) -> Result<AsideList, Failure>;

    /// What would be gone with one of them. It is an error if any part can't be read.
    async fn only_aside(&self, id: &AsideId) -> Result<OnlyAside, Failure>;
}

#[async_trait]
impl AsideFolders for GitFolders {
    /// Goes through the folders, not through the settings: a repo that the user has taken out
    /// there can still have work here.
    async fn put_aside(&self) -> Result<AsideList, Failure> {
        let data = self.linked.data_dir().to_path_buf();
        let found = on_disk(move || Places::find(&data)).await;
        let found = found.map_err(|why| Failure { why, again: true })?;
        let mut list = AsideList {
            entries: Vec::new(),
            unread: found.unread,
        };
        for place in found.repos {
            match self.trash_of(&place).await {
                Ok(trash) => {
                    let entries = trash.entries.iter();
                    list.entries.extend(entries.map(|one| entry(&place, one)));
                    list.unread.extend(trash.unread.iter().map(unread));
                }
                Err(failure) => list.unread.push(UnreadAside {
                    path: shown(&place.path),
                    why: sentence(&without_work(failure).why),
                }),
            }
        }
        list.entries
            .sort_by_key(|entry| std::cmp::Reverse(entry.since));
        Ok(list)
    }

    async fn only_aside(&self, id: &AsideId) -> Result<OnlyAside, Failure> {
        let folders = self.linked.existing(&id.repo).await?;
        let folders = folders.ok_or_else(|| question(GONE))?;
        let trash = all_of(&folders, id.kind).await?;
        let is_it = |one: &&Trashed| folder_name(&one.path) == Some(&id.folder);
        let found = trash.entries.iter().find(is_it);
        let found = found.ok_or_else(|| question(GONE))?;
        let only = folders.only_there(found).await.map_err(failed)?;
        Ok(only_aside(&only))
    }
}

/// Runs on the thread of the work folders.
#[async_trait]
impl AsideFolders for Beside<GitFolders> {
    async fn put_aside(&self) -> Result<AsideList, Failure> {
        self.run(|inner| async move { inner.put_aside().await })
            .await
            .map_err(without_work)
    }

    async fn only_aside(&self, id: &AsideId) -> Result<OnlyAside, Failure> {
        let id = id.clone();
        self.run(|inner| async move { inner.only_aside(&id).await })
            .await
            .map_err(without_work)
    }
}

impl GitFolders {
    async fn trash_of(&self, place: &RepoPlace) -> Result<TrashList, Failure> {
        let folders = self.linked.existing(&place.repo).await?;
        let folders = folders.ok_or_else(|| question(NOT_LINKED))?;
        all_of(&folders, place.kind).await
    }
}

async fn all_of(folders: &WorkFolders, kind: AsideKind) -> Result<TrashList, Failure> {
    let all = match kind {
        AsideKind::WorkFolder => folders.trash().await,
        AsideKind::AgentGit => folders.old_agents().await,
    };
    all.map_err(failed)
}

/// Where the things of a repo are.
struct RepoPlace {
    repo: String,
    kind: AsideKind,
    path: PathBuf,
}

#[derive(Default)]
struct Places {
    /// Only those that have something.
    repos: Vec<RepoPlace>,
    unread: Vec<UnreadAside>,
}

impl Places {
    fn find(data: &Path) -> Self {
        let mut places = Self::default();
        for kind in KINDS {
            let top = data.join(match kind {
                AsideKind::WorkFolder => "trash",
                AsideKind::AgentGit => "git/old",
            });
            for owner in places.folders_in(&top) {
                for path in places.folders_in(&owner) {
                    // Whoever goes through it later says why it can't be read.
                    let is_empty = fs::read_dir(&path).is_ok_and(|mut all| all.next().is_none());
                    if is_empty {
                        continue;
                    }
                    let names = [&owner, &path].map(|path| folder_name(path));
                    let [Some(owner), Some(name)] = names else {
                        places.miss(&path, "Its name is no text.");
                        continue;
                    };
                    places.repos.push(RepoPlace {
                        repo: format!("{owner}/{name}"),
                        kind,
                        path,
                    });
                }
            }
        }
        places
    }

    /// In the order of their names. What isn't there was never needed.
    fn folders_in(&mut self, path: &Path) -> Vec<PathBuf> {
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                self.miss(path, &format!("{}.", error.kind()));
                return Vec::new();
            }
        };
        let mut folders = Vec::new();
        for entry in entries {
            match entry.and_then(|entry| Ok((entry.path(), entry.file_type()?))) {
                Ok((path, kind)) if kind.is_dir() => folders.push(path),
                Ok((path, _)) => self.miss(&path, NO_FOLDER),
                Err(error) => self.miss(path, &format!("{}.", error.kind())),
            }
        }
        folders.sort();
        folders
    }

    fn miss(&mut self, path: &Path, why: &str) {
        self.unread.push(UnreadAside {
            path: shown(path),
            why: sentence(why),
        });
    }
}

fn entry(place: &RepoPlace, one: &Trashed) -> AsideEntry {
    let stays_until = match place.kind {
        AsideKind::WorkFolder => Some(one.stays_until()),
        AsideKind::AgentGit => None,
    };
    AsideEntry {
        id: AsideId {
            repo: place.repo.clone(),
            kind: place.kind,
            folder: folder_name(&one.path).unwrap_or_default().into(),
        },
        branch: clean(&one.branch),
        story: None,
        since: one.since,
        stays_until,
        path: shown(&one.path),
    }
}

fn unread(one: &UnreadTrash) -> UnreadAside {
    UnreadAside {
        path: shown(&one.path),
        why: sentence(&one.why.to_string()),
    }
}

fn only_aside(only: &OnlyThere) -> OnlyAside {
    OnlyAside {
        own: first_of(&only.own, commit),
        agent: first_of(&only.agent.commits, commit),
        staged: first_of(&only.agent.staged, |file| shown(&file.path)),
        files: only.files.as_ref().map(|files| AsideFiles {
            changed: paths(&files.changed),
            new: paths(&files.new),
            ignored: paths(&files.ignored),
        }),
        repos: paths(&only.repos),
        too_deep: paths(&only.too_deep),
    }
}

fn paths(paths: &[PathBuf]) -> FirstOf<String> {
    first_of(paths, |path| shown(path))
}

fn commit(commit: &LostCommit) -> AsideCommit {
    AsideCommit {
        id: sha(&commit.id),
        title: cut_after(&clean(&commit.title), LONGEST),
        date: commit.date,
        is_amended: commit.is_amended,
    }
}

fn first_of<T, S>(all: &[T], show: impl Fn(&T) -> S) -> FirstOf<S> {
    FirstOf {
        first: all.iter().take(MOST).map(show).collect(),
        total: all.len(),
    }
}

fn shown(path: &Path) -> String {
    clean(&path.display().to_string())
}

fn sentence(text: &str) -> String {
    format!("{}.", clean(text).trim_end_matches('.'))
}

fn folder_name(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}
