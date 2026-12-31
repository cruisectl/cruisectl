//! What was put aside in all repos, for the user. A look asks no remote and changes nothing.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use async_trait::async_trait;

use super::beside::Beside;
use super::failure::without_work;
use super::{GitFolders, failed, look_at_programs, main_of, question, quiet, sha, without_stop};
use crate::clean::clean;
use crate::domain::put_aside::{
    AsideCommit, AsideDeletion, AsideEntry, AsideFiles, AsideId, AsideKind, AsideList, AsideMark,
    FirstOf, OnlyAside, PutBack, RescuedWork, UnreadAside,
};
use crate::engine::create::on_disk;
use crate::engine::text::sentence;
use crate::engine::works::Failure;
use crate::files::was_never_there;
use crate::git::{
    GitError, GivenUp, LostCommit, OnlyThere, RepoName, Rescued, Taken, TrashList, Trashed,
    UnreadTrash, WorkFolder, WorkFolders,
};

/// Of each kind of thing in an entry. Nobody reads more, and a folder can have thousands.
const MOST: usize = 200;
const KINDS: [AsideKind; 3] = [
    AsideKind::WorkFolder,
    AsideKind::AgentGit,
    AsideKind::LeftByAgent,
];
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

    /// The branch of one of them, as Git writes it. It is not safe to show.
    async fn branch_aside(&self, id: &AsideId) -> Result<String, Failure>;

    /// Puts one of them back, but never over anything else. Nobody else may work on its branch
    /// meanwhile.
    async fn put_back(&self, id: &AsideId) -> Result<PutBack, Failure>;

    /// Deletes one of them for good, but only with the mark of all that it has now. Asks the
    /// remote first, since commits that were there before can be missing by now. Nobody else
    /// may work on its branch meanwhile.
    async fn delete_aside(
        &self,
        id: &AsideId,
        agreed: Option<&AsideMark>,
    ) -> Result<AsideDeletion, Failure>;
}

#[async_trait]
impl AsideFolders for GitFolders {
    /// Goes through our data folder only. A repo that the user has taken out of the settings
    /// can still have work here, and one on a disk that hangs must not hide the others.
    async fn put_aside(&self) -> Result<AsideList, Failure> {
        self.in_data(AsidePlaces::list).await
    }

    async fn only_aside(&self, id: &AsideId) -> Result<OnlyAside, Failure> {
        let (found, folders) = self.open_aside(id).await?;
        let only = folders.only_there(&found).await.map_err(failed)?;
        Ok(only_aside(&only))
    }

    async fn branch_aside(&self, id: &AsideId) -> Result<String, Failure> {
        Ok(self.find_aside(id).await?.branch)
    }

    async fn put_back(&self, id: &AsideId) -> Result<PutBack, Failure> {
        let (found, folders) = self.open_aside(id).await?;
        self.check_quiet(&folders, &found).await?;
        let is_taken = |error| in_its_place(error, &found);
        if id.kind == AsideKind::WorkFolder {
            let folder = folders.restore(&found).await.map_err(is_taken)?;
            return Ok(PutBack::WorkFolder(shown(folder.path())));
        }
        let folder = folders.find(&found.branch).await.map_err(is_taken)?;
        // What an agent has left had no work folder. One that is there now belongs to later work.
        if let Some(folder) = folder.filter(|_| id.kind == AsideKind::AgentGit) {
            folders.restore_agent(&found).await.map_err(is_taken)?;
            return Ok(PutBack::AgentGit(shown(folder.path())));
        }
        // The new work folder starts where the branch is now.
        let folders = self.linked.newest(&id.repo).await?;
        let main = main_of(&folders).await?;
        let rescued = folders.rescue(&found, &main).await.map_err(is_taken)?;
        let Some(rescued) = rescued else {
            return Err(question(format!(
                "The agent has no commits there that GitHub lacks, so nothing was put back. If it \
                 has staged files or other repos, they are in {}",
                shown(&found.path)
            )));
        };
        Ok(PutBack::NewFolder(rescued_work(&rescued)))
    }

    async fn delete_aside(
        &self,
        id: &AsideId,
        agreed: Option<&AsideMark>,
    ) -> Result<AsideDeletion, Failure> {
        let (found, folders) = self.open_aside(id).await?;
        self.check_quiet(&folders, &found).await?;
        check_visitor(&found).await?;
        let folders = self.linked.newest(&id.repo).await.map_err(not_asked)?;
        // That can take long, and somebody can have opened one meanwhile.
        check_visitor(&found).await?;
        let agreed = agreed.map(|mark| &*mark.0);
        let given_up = folders.give_up(&found, agreed).await;
        Ok(
            match given_up.map_err(|error| not_deleted(error, &found))? {
                GivenUp::Deleted { rest } => AsideDeletion::Deleted {
                    rest: rest.as_deref().map(shown),
                },
                GivenUp::Asks(loss) => AsideDeletion::Asks {
                    only: Box::new(only_aside(&loss.only)),
                    mark: AsideMark(loss.mark),
                },
            },
        )
    }
}

async fn check_visitor(found: &Trashed) -> Result<(), Failure> {
    if !look_at_programs(&found.path, quiet::has_visitor).await? {
        return Ok(());
    }
    Err(question(format!(
        "A terminal or another program is still open in {}. Close it, then try again",
        shown(&found.path)
    )))
}

impl GitFolders {
    /// Fails if one of our programs still runs where the work of an entry was.
    async fn check_quiet(&self, folders: &WorkFolders, found: &Trashed) -> Result<(), Failure> {
        self.check_folder(&folders.folder_of(&found.branch)).await
    }

    /// The same for a work folder.
    pub(super) async fn check_folder(&self, folder: &WorkFolder) -> Result<(), Failure> {
        if self.is_folder_quiet(folder).await? {
            return Ok(());
        }
        let path = shown(folder.path());
        Err(Failure {
            why: format!("A program from earlier still runs in the work folder {path}"),
            again: true,
        })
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

    async fn branch_aside(&self, id: &AsideId) -> Result<String, Failure> {
        let id = id.clone();
        self.run(|inner| async move { inner.branch_aside(&id).await })
            .await
            .map_err(without_work)
    }

    async fn put_back(&self, id: &AsideId) -> Result<PutBack, Failure> {
        let id = id.clone();
        self.run(|inner| async move { inner.put_back(&id).await })
            .await
            .map_err(without_work)
    }

    async fn delete_aside(
        &self,
        id: &AsideId,
        agreed: Option<&AsideMark>,
    ) -> Result<AsideDeletion, Failure> {
        let (id, agreed) = (id.clone(), agreed.cloned());
        self.run(|inner| async move { inner.delete_aside(&id, agreed.as_ref()).await })
            .await
            .map_err(without_work)
    }
}

impl GitFolders {
    async fn find_aside(&self, id: &AsideId) -> Result<Trashed, Failure> {
        let repo = RepoName::parse(&id.repo).map_err(failed)?;
        let id = id.clone();
        self.in_data(move |data| find(data, &repo, &id)).await?
    }

    /// One of them, and the work folders of its repo.
    async fn open_aside(&self, id: &AsideId) -> Result<(Trashed, WorkFolders), Failure> {
        let found = self.find_aside(id).await?;
        Ok((found, self.with_git_data(&id.repo).await?))
    }

    /// The work folders of a repo that we have linked before. It asks no remote.
    pub(super) async fn with_git_data(&self, repo: &str) -> Result<WorkFolders, Failure> {
        if let Some(folders) = self.linked.existing(repo).await? {
            return Ok(folders);
        }
        let repo = RepoName::parse(repo).map_err(failed)?;
        let has_store = self.linked.has_store(&repo).await?;
        Err(question(if has_store { MOVED } else { NO_STORE }))
    }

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
        AsideKind::LeftByAgent => TrashList::left_by_agents(data, repo),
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

/// Nothing was moved then.
fn in_its_place(error: GitError, found: &Trashed) -> Failure {
    let there = match &error {
        GitError::Changed(path) if *path == found.path => {
            return question(format!(
                "Somebody has changed {} by hand, so it can't be put back. Take what you need \
                 from there",
                shown(path)
            ));
        }
        GitError::Damaged { why, .. } => {
            return question(format!(
                "Git can't read all of {} ({}), so nothing was put back. It stays there. Take \
                 what you need from there, or repair it and try again",
                shown(&found.path),
                clean(without_stop(why).as_str())
            ));
        }
        GitError::Taken(Taken::WorkFolder(folder)) => folder.path(),
        GitError::Taken(Taken::Path(path)) | GitError::Changed(path) => path,
        _ => return failed(error),
    };
    question(format!(
        "{} is in its place now, so nothing was put back. Move that away first, or take what \
         you need from {}",
        shown(there),
        shown(&found.path)
    ))
}

/// Without its answer, nobody knows which commits would be lost.
fn not_asked(mut failure: Failure) -> Failure {
    let why = ". Nothing was deleted, because GitHub has to say first which commits it has";
    failure.why.push_str(why);
    failure
}

/// What can't be read stays, since nobody knows what would be lost.
pub(super) fn not_deleted(error: GitError, found: &Trashed) -> Failure {
    let is_unreadable = match &error {
        GitError::Missing(_) | GitError::Taken(_) => return question(GONE),
        GitError::Mounted(path) => {
            return question(format!(
                "Something else is mounted at {}, so nothing was deleted. Unmount it, then try \
                 again",
                shown(path)
            ));
        }
        GitError::File { path, .. } => path.starts_with(&found.path),
        // Git was only asked about what is in it.
        GitError::Failed(_) => true,
        _ => false,
    };
    let mut failure = failed(error);
    // Whoever deletes it by hand skips all checks, so nobody is told to because of something
    // that passes.
    if failure.again && !is_unreadable {
        failure.why.push_str(". Nothing was deleted");
        return failure;
    }
    question(format!(
        "{}. So nothing was deleted. Look into {} yourself, and delete it by hand if you don't \
         need it",
        failure.why,
        shown(&found.path)
    ))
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
                AsideKind::LeftByAgent => "agents",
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
        stays_until: match kind {
            AsideKind::WorkFolder | AsideKind::AgentGit => Some(one.stays_until()),
            AsideKind::LeftByAgent => None,
        },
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

pub(super) fn rescued_work(rescued: &Rescued) -> RescuedWork {
    RescuedWork {
        path: shown(rescued.created.folder.path()),
        commits: first_of(&rescued.commits, commit),
        staged: first_of(&rescued.staged, |file| shown(&file.path)),
        repos: paths(&rescued.repos),
    }
}

pub(super) fn paths(paths: &[PathBuf]) -> FirstOf<String> {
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

pub(super) fn first_of<T, S>(all: &[T], show: impl Fn(&T) -> S) -> FirstOf<S> {
    FirstOf {
        first: all.iter().take(MOST).map(show).collect(),
        total: all.len(),
    }
}

pub(super) fn shown(path: &Path) -> String {
    clean(&path.display().to_string())
}

fn not_open(error: &io::Error) -> String {
    format!("Could not open it: {}", error.kind())
}

fn folder_name(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}
