//! Work folders that were removed. They stay for two weeks, and nothing in
//! them is packed or cleaned up in that time.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;

use super::error::{GitError, Taken};
use super::files::{on_disk, rename};
use super::import::{AGENT, in_trash};
use super::lock::Lock;
use super::own_port::forget_port;
use super::repack::Most;
use super::repo::RepoName;
use super::walk::{Entry, Place, delete};
use super::work_folder::{WorkFolder, WorkFolders, check, name_of, read_branch};
use crate::files::was_never_there;

/// The Git folder of a work folder.
const DATA: &str = ".git";
const TIME: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// A work folder in the trash, or an old Git folder of an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trashed {
    pub branch: String,
    pub since: Timestamp,
    pub path: PathBuf,
}

/// Everything that was put aside in one place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrashList {
    /// The newest first.
    pub entries: Vec<Trashed>,
    /// There can be work in these too.
    pub unread: Vec<UnreadTrash>,
}

/// An entry, or the whole place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadTrash {
    pub path: PathBuf,
    pub why: GitError,
    /// Anything can be in it then.
    pub is_whole_place: bool,
}

impl UnreadTrash {
    fn can_hide(&self, branch: &str) -> bool {
        let name = self.path.file_name().and_then(|name| name.to_str());
        let of = name.and_then(|name| name.split_once('~'));
        self.is_whole_place || of.is_some_and(|(_, of)| of == name_of(branch))
    }
}

impl Trashed {
    /// The clean-up doesn't delete it before that, and also leaves it later if it has new work.
    pub fn stays_until(&self) -> Timestamp {
        self.since.checked_add(TIME).unwrap_or(Timestamp::MAX)
    }

    /// The name says everything, so that moving a folder is a single step.
    fn at(path: PathBuf, names: &Path) -> Result<Self, GitError> {
        let name = path.file_name().and_then(|name| name.to_str());
        let parts = name.and_then(|name| name.split_once('~'));
        let read = |(since, branch): (&str, &str)| {
            let since = Timestamp::from_millisecond(since.parse().ok()?).ok()?;
            Some(
                read_branch(names, branch)
                    .transpose()?
                    .map(|branch| (since, branch)),
            )
        };
        match parts.and_then(read) {
            Some(found) => found.map(|(since, branch)| Self {
                branch,
                since,
                path,
            }),
            None => Err(GitError::UnknownName(path)),
        }
    }
}

impl TrashList {
    /// All removed work folders, the newest first. It needs nothing but our data folder: the user can
    /// have taken the repo out of the settings, moved it, or have it on a disk that hangs.
    pub fn of_work_folders(data_dir: &Path, repo: &RepoName) -> Self {
        Self::of(data_dir, "trash", repo)
    }

    /// The same for [`WorkFolders::old_agents`].
    pub fn of_old_agents(data_dir: &Path, repo: &RepoName) -> Self {
        Self::of(data_dir, "git/old", repo)
    }

    /// The Git folders of agents whose work folder was moved or deleted by hand. Nobody has put
    /// them aside, so the time is the one of the last change there, and nothing deletes them.
    pub fn left_by_agents(data_dir: &Path, repo: &RepoName) -> Self {
        let [agents, works, names] =
            ["agents", "work", "git/names"].map(|kind| place_in(data_dir, kind, repo));
        Self::read_each(&agents, |path| left_at(path, &works, &names))
    }

    fn of(data_dir: &Path, kind: &str, repo: &RepoName) -> Self {
        let [folder, names] = [kind, "git/names"].map(|kind| place_in(data_dir, kind, repo));
        Self::read(&folder, &names)
    }

    fn read(folder: &Path, names: &Path) -> Self {
        Self::read_each(folder, |path| Trashed::at(path, names).map(Some))
    }

    /// The newest one of this branch. Of the older ones, it has taken over what still counts.
    /// It is an error if there can be one that nobody can read.
    pub fn last_of(self, branch: &str) -> Result<Option<Trashed>, GitError> {
        let mut unread = self.unread.into_iter();
        if let Some(hidden) = unread.find(|unread| unread.can_hide(branch)) {
            return Err(hidden.why);
        }
        let mut entries = self.entries.into_iter();
        Ok(entries.find(|trashed| trashed.branch == branch))
    }

    fn read_each(
        folder: &Path,
        read: impl Fn(PathBuf) -> Result<Option<Trashed>, GitError>,
    ) -> Self {
        let mut list = Self::default();
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            // Nothing was ever put there.
            Err(error) if error.kind() == ErrorKind::NotFound && was_never_there(folder) => {
                return list;
            }
            Err(error) => {
                list.miss_whole(folder, &error);
                return list;
            }
        };
        for entry in entries {
            match entry {
                Ok(entry) => match read(entry.path()) {
                    Ok(trashed) => list.entries.extend(trashed),
                    Err(why) => list.miss(&entry.path(), why),
                },
                Err(error) => list.miss_whole(folder, &error),
            }
        }
        list.entries
            .sort_by_key(|trashed| std::cmp::Reverse(trashed.since));
        list
    }

    fn miss(&mut self, path: &Path, why: GitError) {
        let path = path.to_path_buf();
        self.unread.push(UnreadTrash {
            path,
            why,
            is_whole_place: false,
        });
    }

    fn miss_whole(&mut self, place: &Path, error: &io::Error) {
        self.unread.push(UnreadTrash {
            path: place.to_path_buf(),
            why: GitError::file(place, error),
            is_whole_place: true,
        });
    }
}

/// The store has the same path for it, without links.
fn place_in(data_dir: &Path, kind: &str, repo: &RepoName) -> PathBuf {
    let data = data_dir.canonicalize();
    let data = data.unwrap_or_else(|_| data_dir.to_path_buf());
    data.join(kind).join(repo.as_str())
}

/// `None` if there is a work folder for it.
fn left_at(path: PathBuf, works: &Path, names: &Path) -> Result<Option<Trashed>, GitError> {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Err(GitError::UnknownName(path));
    };
    let folder = works.join(name);
    let Some(branch) = read_branch(names, name)? else {
        return Err(GitError::UnknownName(path));
    };
    if is_work_folder(&folder)? {
        return Ok(None);
    }
    let changed = path.metadata().and_then(|data| data.modified());
    let since = changed.and_then(|time| Timestamp::try_from(time).map_err(io::Error::other));
    let since = since.map_err(|error| GitError::file(&path, &error))?;
    Ok(Some(Trashed {
        branch,
        since,
        path,
    }))
}

/// Whether [`check`] takes it for one, or an error if it can't be seen. An empty folder in its
/// place, or a link to where the user has moved it, is none.
pub(super) fn is_work_folder(folder: &Path) -> Result<bool, GitError> {
    let data = folder.join(".git");
    match fs::read_dir(&data) {
        Ok(_) => Ok(check(folder).is_ok()),
        Err(error) if error.kind() == ErrorKind::NotADirectory => Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound && was_never_there(&data) => Ok(false),
        Err(error) => Err(GitError::file(folder, &error)),
    }
}

impl WorkFolders {
    /// Everything in this folder of ours, such as the trash, the newest first.
    pub(super) async fn all_in(&self, kind: &str) -> Result<TrashList, GitError> {
        let (folder, names) = (self.place(kind), self.names());
        on_disk(move || Ok(TrashList::read(&folder, &names))).await
    }

    /// Puts a work folder back to where it was.
    pub async fn restore(&self, trashed: &Trashed) -> Result<WorkFolder, GitError> {
        let _lock = self.lock(&trashed.branch).await?;
        if trashed.path.parent() != Some(&self.place("trash")) {
            return Err(GitError::Missing(trashed.path.clone()));
        }
        // In its place, anything else would block the branch.
        let path = trashed.path.clone();
        on_disk(move || check(&path)).await?;
        let folder = self.folder_of(&trashed.branch);
        match self.check(&folder).await {
            Err(GitError::Missing(_)) => {}
            Ok(()) => return Err(Taken::WorkFolder(folder).into()),
            Err(_) => return Err(Taken::Path(folder.path).into()),
        }
        let path = trashed.path.clone();
        on_disk(move || forget_port(&path)).await?;
        self.replace_agent(&trashed.branch, &trashed.path, &folder.path)
            .await?;
        // The next action in the folder tries again.
        if let Err(error) = self.take_out(&folder).await {
            tracing::warn!("the Git folder of the agent is still in the work folder: {error}");
        }
        Ok(folder)
    }

    /// Deletes what has been in the trash for two weeks, and says how many
    /// work folders that were. One in which anything has changed since then stays.
    /// Also deletes the old Git folders of agents, but none with commits or staged
    /// files that the remote lacks.
    /// Meant for the start of the program: it packs the store anew if needed.
    pub async fn clean_up(&self, now: Timestamp) -> Result<usize, GitError> {
        if let Err(error) = self.store.repack(Most::default()).await {
            tracing::warn!("could not pack the store anew: {error}");
        }
        self.empty("git/old", now).await?;
        self.empty("trash", now).await
    }

    async fn empty(&self, kind: &str, now: Timestamp) -> Result<usize, GitError> {
        let mut count = 0;
        let TrashList { entries, unread } = self.all_in(kind).await?;
        for UnreadTrash { path, why, .. } in unread {
            tracing::warn!("kept {}: {why}", path.display());
        }
        for trashed in entries {
            if now < trashed.stays_until() {
                continue;
            }
            // Someone could be about to restore it.
            let Some(_lock) = Lock::try_take(&self.lock_file(&trashed.branch)?)? else {
                continue;
            };
            let has_work = match kind {
                "git/old" => self.keeps_agent(&trashed).await,
                _ => has_new_work(&trashed).await,
            };
            if has_work {
                continue;
            }
            self.delete_soon(&trashed.path).await?;
            count += 1;
        }
        Ok(count)
    }

    /// Nobody can take half a folder for a whole one.
    pub(super) async fn delete_soon(&self, folder: &Path) -> Result<(), GitError> {
        let gone = self.store.scratch.name();
        rename(folder, &gone).await?;
        delete_all(gone).await;
        Ok(())
    }

    /// Work that nobody else has is never deleted because of its age.
    async fn keeps_agent(&self, old: &Trashed) -> bool {
        let has_work = self.has_agent_work(&old.path).await;
        has_work.unwrap_or_else(|error| {
            tracing::warn!("kept what an agent left behind: {error}");
            true
        })
    }

    /// Together with the Git folder of its agent, which goes first. If only
    /// that happened, `enter` takes it back.
    ///
    /// `since` is a time before somebody looked at what is in it. Whatever changes after
    /// that is new work, which nobody has seen.
    pub(super) async fn move_to_trash(
        &self,
        folder: &WorkFolder,
        since: Timestamp,
    ) -> Result<Trashed, GitError> {
        let since = since.as_millisecond();
        let name = format!("{since}~{}", name_of(&folder.branch));
        let trashed = Trashed::at(self.place("trash").join(name), &self.names());
        let trashed = trashed.map_err(|_| GitError::Changed(folder.path.clone()))?;
        let git = self.agent_of(&folder.branch);
        if git.exists() {
            rename(&git, &in_trash(&folder.path)).await?;
        }
        rename(&folder.path, &trashed.path).await?;
        Ok(trashed)
    }
}

/// Deletes what was moved out of the way. If not all of it can be deleted, this says where the
/// rest is, and the next start of the program tries again.
pub(super) async fn delete_all(gone: PathBuf) -> Option<PathBuf> {
    let place = gone.clone();
    let deleted = on_disk(move || delete(&gone).map_err(|error| GitError::file(&gone, &error)));
    let error = deleted.await.err()?;
    tracing::warn!("could not delete all of a folder: {error}");
    Some(place)
}

/// Whether anything in it was changed after it was moved. A terminal or an editor can go
/// along, and then somebody works on there. What can't be read could be such work too.
async fn has_new_work(trashed: &Trashed) -> bool {
    let (path, since) = (trashed.path.clone(), trashed.since.as_millisecond());
    let has_new = on_disk(move || {
        let is_new = |entry: &Entry| {
            // These two change when the Git folder of the agent moves in.
            let is_ours = entry.is_folder && [DATA, AGENT].map(Path::new).contains(&&*entry.path);
            let changed = entry.changed.map(Timestamp::as_millisecond);
            !is_ours && changed.is_none_or(|changed| changed > since)
        };
        let place = Place::open(&path);
        let has_new = place.and_then(|place| place.has_any(&mut { is_new }));
        has_new.map_err(|error| GitError::file(&path, &error))
    });
    let path = trashed.path.display();
    match has_new.await {
        Ok(false) => false,
        Ok(true) => {
            tracing::warn!("kept {path}, since it was changed after it was moved there");
            true
        }
        Err(error) => {
            tracing::warn!("kept {path}: {error}");
            true
        }
    }
}
