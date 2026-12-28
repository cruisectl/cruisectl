//! What was put aside in all repos, for the user. It asks no remote and changes nothing.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use async_trait::async_trait;

use super::beside::Beside;
use super::failure::without_work;
use super::{GitFolders, failed, question, sha};
use crate::clean::clean;
use crate::domain::put_aside::{
    AsideCommit, AsideEntry, AsideFiles, AsideId, AsideKind, AsideList, FirstOf, OnlyAside,
    UnreadAside,
};
use crate::engine::create::on_disk;
use crate::engine::text::sentence;
use crate::engine::works::Failure;
use crate::files::was_never_there;
use crate::git::{LostCommit, OnlyThere, RepoName, TrashList, Trashed, UnreadTrash};

/// Of each kind of thing in an entry. Nobody reads more, and a folder can have thousands.
const MOST: usize = 200;
const KINDS: [AsideKind; 2] = [AsideKind::WorkFolder, AsideKind::AgentGit];
pub(super) const GONE: &str = "It isn't there any more, so look at the list again";
/// The next work or session in a repo loads our Git data of it again.
pub(super) const NO_STORE: &str = "cruisectl has no Git data of its repo any more. Start on a \
     story in that repo, which loads it again, and then look here again";
pub(super) const MOVED: &str = "The address of its repo has changed since, or the repo has no \
     remote any more. Set the old address again, or start on a story in that repo, and then \
     look here again";
const NO_FOLDER: &str = "It is no folder.";
const NO_TEXT: &str = "Its name is no text.";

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
    /// Goes through our data folder only. A repo that the user has taken out of the settings
    /// can still have work here, and one on a disk that hangs must not hide the others.
    async fn put_aside(&self) -> Result<AsideList, Failure> {
        self.in_data(AsidePlaces::list).await
    }

    async fn only_aside(&self, id: &AsideId) -> Result<OnlyAside, Failure> {
        let repo = RepoName::parse(&id.repo).map_err(failed)?;
        let (of, wanted) = (repo.clone(), id.clone());
        let found = self.in_data(move |data| find(data, &of, &wanted)).await??;
        let Some(folders) = self.linked.existing(&id.repo).await? else {
            let has_store = self.linked.has_store(&repo).await?;
            return Err(question(if has_store { MOVED } else { NO_STORE }));
        };
        let only = folders.only_there(&found).await.map_err(failed)?;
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
    async fn in_data<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Path) -> T + Send + 'static,
    ) -> Result<T, Failure> {
        let data = self.linked.data_dir().to_path_buf();
        let found = on_disk(move || read(&data)).await;
        found.map_err(|why| Failure { why, again: true })
    }
}

fn trash_of(data: &Path, repo: &RepoName, kind: AsideKind) -> TrashList {
    match kind {
        AsideKind::WorkFolder => TrashList::of_work_folders(data, repo),
        AsideKind::AgentGit => TrashList::of_old_agents(data, repo),
    }
}

/// It is only gone if everything there could be read.
fn find(data: &Path, repo: &RepoName, id: &AsideId) -> Result<Trashed, Failure> {
    let trash = trash_of(data, repo, id.kind);
    let is_it = |path: &Path| folder_name(path) == Some(&id.folder);
    if let Some(found) = trash.entries.into_iter().find(|one| is_it(&one.path)) {
        return Ok(found);
    }
    let is_place = |path: &Path| path.ends_with(repo.as_str());
    let mut unread = trash.unread.into_iter();
    let unread = unread.find(|one| is_it(&one.path) || is_place(&one.path));
    Err(unread.map_or_else(|| question(GONE), |one| failed(one.why)))
}

/// Where the things of all repos are.
struct AsidePlaces {
    list: AsideList,
}

impl AsidePlaces {
    fn list(data: &Path) -> AsideList {
        let mut places = Self {
            list: AsideList::default(),
        };
        for kind in KINDS {
            let top = data.join(match kind {
                AsideKind::WorkFolder => "trash",
                AsideKind::AgentGit => "git/old",
            });
            for owner in places.folders_in(&top) {
                for path in places.folders_in(&owner) {
                    places.add(data, kind, &path);
                }
            }
        }
        let mut list = places.list;
        list.entries
            .sort_by_key(|entry| std::cmp::Reverse(entry.since));
        list
    }

    fn add(&mut self, data: &Path, kind: AsideKind, path: &Path) {
        let names = [path.parent(), Some(path)].map(|path| path.and_then(folder_name));
        let [Some(owner), Some(name)] = names else {
            return self.miss(path, NO_TEXT);
        };
        let repo = match RepoName::parse(&format!("{owner}/{name}")) {
            Ok(repo) => repo,
            Err(error) => return self.miss(path, &error.to_string()),
        };
        let trash = trash_of(data, &repo, kind);
        let entries = trash.entries.iter();
        let entries = entries.map(|one| entry(repo.as_str(), kind, one));
        self.list.entries.extend(entries);
        self.list.unread.extend(trash.unread.iter().map(unread));
    }

    /// In the order of their names.
    fn folders_in(&mut self, path: &Path) -> Vec<PathBuf> {
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound && was_never_there(path) => {
                return Vec::new();
            }
            Err(error) => {
                self.miss(path, &not_open(&error));
                return Vec::new();
            }
        };
        let mut folders = Vec::new();
        for entry in entries {
            match entry.and_then(|entry| Ok((entry.path(), entry.file_type()?))) {
                Ok((path, kind)) if kind.is_dir() => folders.push(path),
                Ok((path, _)) => self.miss(&path, NO_FOLDER),
                Err(error) => self.miss(path, &not_open(&error)),
            }
        }
        folders.sort();
        folders
    }

    fn miss(&mut self, path: &Path, why: &str) {
        self.list.unread.push(UnreadAside {
            path: shown(path),
            why: sentence(why),
        });
    }
}

fn entry(repo: &str, kind: AsideKind, one: &Trashed) -> AsideEntry {
    AsideEntry {
        id: AsideId {
            repo: repo.into(),
            kind,
            folder: folder_name(&one.path).unwrap_or_default().into(),
        },
        branch: clean(&one.branch),
        story: None,
        since: one.since,
        stays_until: one.stays_until(),
        path: shown(&one.path),
    }
}

fn unread(one: &UnreadTrash) -> UnreadAside {
    UnreadAside {
        path: shown(&one.path),
        why: sentence(&one.why.to_string()),
    }
}

pub(super) fn only_aside(only: &OnlyThere) -> OnlyAside {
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
        title: clean(&commit.title),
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

fn not_open(error: &io::Error) -> String {
    format!("Could not open it: {}", error.kind())
}

fn folder_name(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}
