//! Puts copies of files that Git ignores into a work folder and takes them away again, without
//! ever losing what somebody else has written there.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
use rustix::fs::{MemfdFlags, memfd_create};
use serde::{Deserialize, Serialize};

use super::blobs::one_line;
use super::error::GitError;
use super::files::{is_missing, on_disk, private_folder};
use super::originals::{Copy, MOST, rights};
use super::stand_in::StandIn;
use super::walk::{self, Place};
use super::work_folder::WorkFolder;
use crate::files::replace;

/// Both lie in the Git folder of the work folder.
const LIST: &str = "cruisectl-given.json";
const AREA: &str = "cruisectl-given";
const VERSION: u32 = 1;

/// What was copied into a work folder so far, or into a copy of it for tests. The names were text, so none gets lost.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct List {
    version: u32,
    /// By the path, the IDs of all contents that were ever meant for it, also as Git would
    /// save them with other ends of lines. None of them may get into a commit.
    files: BTreeMap<String, Vec<String>>,
    /// The same only for copies that are there, with the content that was placed last. An older
    /// one can be there because the user wants it. While files are copied, the new content
    /// counts too.
    placed: BTreeMap<String, Vec<String>>,
}

impl List {
    /// Before a file is copied that Git could save with this ID.
    pub fn keep_out(&mut self, path: &Path, id: &str) {
        add(&mut self.files, path, id);
    }

    /// Before the one with this ID is placed in the work folder.
    pub fn announce(&mut self, path: &Path, id: &str) {
        add(&mut self.placed, path, id);
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Where a copy was ever meant to be.
    pub fn paths(&self) -> HashSet<PathBuf> {
        self.files.keys().map(PathBuf::from).collect()
    }

    pub fn has(&self, path: &Path) -> bool {
        path.to_str()
            .is_some_and(|path| self.files.contains_key(path))
    }

    /// The IDs of all contents that were ever meant for each path.
    pub fn contents(&self) -> impl Iterator<Item = (PathBuf, &str)> {
        let files = self.files.iter();
        files.flat_map(|(path, ids)| ids.iter().map(move |id| (path.into(), id.as_str())))
    }

    /// After that. `before` is the list without it, for a file that isn't ours and stays.
    pub fn settle(&mut self, path: &Path, id: &str, is_ours: bool, before: &Self) {
        let ids = if is_ours {
            Some(vec![id.into()])
        } else {
            before.placed.get(&key(path)).cloned()
        };
        match ids {
            Some(ids) => drop(self.placed.insert(key(path), ids)),
            None => self.forget(path),
        }
    }

    /// There is no copy at this path any more.
    pub fn forget(&mut self, path: &Path) {
        self.placed.remove(&key(path));
    }

    /// The copies that are there, by their path.
    pub fn placed_ids(self) -> BTreeMap<String, Vec<String>> {
        self.placed
    }

    pub fn placed(&self) -> impl Iterator<Item = PathBuf> {
        self.placed.keys().map(PathBuf::from)
    }

    pub fn is_placed(&self, path: &Path, id: &str) -> bool {
        let ids = self.placed.get(&key(path));
        ids.is_some_and(|ids| ids.iter().any(|known| known == id))
    }
}

fn add(list: &mut BTreeMap<String, Vec<String>>, path: &Path, id: &str) {
    let ids = list.entry(key(path)).or_default();
    if !ids.iter().any(|known| known == id) {
        ids.push(id.into());
    }
}

fn key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// What is at a path of the work folder.
#[derive(PartialEq, Eq)]
enum Now {
    Nothing,
    /// A file with this ID.
    File(String),
    /// Something that is no copy of ours for sure.
    Other,
}

/// Our part of the Git folder of a work folder. New files are made there, and old ones are
/// moved there before they are deleted. In the work folder, a file that was left behind could
/// get into a commit.
pub(super) struct Area {
    pub root: PathBuf,
    list: PathBuf,
    all: PathBuf,
    pub new: PathBuf,
    old: PathBuf,
}

impl Area {
    pub fn new(folder: &WorkFolder) -> Self {
        let all = folder.data().join(AREA);
        Self {
            root: folder.path.clone(),
            list: folder.data().join(LIST),
            new: all.join("new"),
            old: all.join("old"),
            all,
        }
    }

    /// Fails if it can't be read. Without it, nobody would know which files are copies.
    pub async fn list(&self) -> Result<List, GitError> {
        let file = self.list.clone();
        on_disk(move || {
            let text = match fs::read(&file) {
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    return Ok(List {
                        version: VERSION,
                        ..List::default()
                    });
                }
                text => text.map_err(|error| GitError::file(&file, &error))?,
            };
            let list = serde_json::from_slice::<List>(&text).ok();
            let list = list.filter(|list| list.version == VERSION);
            list.ok_or_else(|| GitError::file(&file, &ErrorKind::InvalidData.into()))
        })
        .await
    }

    pub async fn save(&self, list: &List) -> Result<(), GitError> {
        let file = self.list.clone();
        let text = serde_json::to_vec(list).map_err(|error| GitError::Failed(error.to_string()))?;
        on_disk(move || replace(&file, text).map_err(|error| GitError::file(&file, &error))).await
    }

    /// Puts back what was moved away without a new file in its place, and deletes the rest.
    pub async fn tidy(&self) -> Result<(), GitError> {
        let (root, all, old) = (self.root.clone(), self.all.clone(), self.old.clone());
        on_disk(move || {
            if !all.exists() {
                return Ok(());
            }
            if old.exists() {
                let (here, away) = (open(&root)?, open(&old)?);
                let mut files = Vec::new();
                let walked = away.walk(&mut |entry| {
                    if !entry.is_folder {
                        files.push(entry.path.clone());
                    }
                });
                walked.map_err(|error| GitError::file(&old, &error))?;
                for path in files.iter().filter(|path| !here.has(path)) {
                    let back = here.give(path, &away);
                    back.map_err(|error| GitError::file(root.join(path), &error))?;
                }
            }
            walk::delete(&all).map_err(|error| GitError::file(&all, &error))
        })
        .await
    }

    /// Puts the new file with this ID into the work folder, if there is nothing or an unchanged
    /// copy. Returns whether the file there is ours.
    pub async fn put(
        &self,
        own: &StandIn<'_>,
        list: &List,
        copy: &Copy,
        id: &str,
    ) -> Result<bool, GitError> {
        let path = copy.path.as_path();
        match self.now(own, &self.root, path).await? {
            Now::File(now) if now == id => {
                self.restrict(path, copy.is_program).await?;
                return Ok(true);
            }
            Now::Nothing => {}
            _ if self.take(own, list, path).await? => {}
            _ => return Ok(false),
        }
        let (root, new, path) = (self.root.clone(), self.new.clone(), path.to_path_buf());
        on_disk(move || match open(&root)?.give(&path, &open(&new)?) {
            Ok(()) => Ok(true),
            // Somebody was faster.
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(GitError::file(root.join(&path), &error)),
        })
        .await
    }

    /// Whether [`Self::put`] would leave the file with this ID there.
    pub async fn has_room(
        &self,
        own: &StandIn<'_>,
        list: &List,
        path: &Path,
        id: &str,
    ) -> Result<bool, GitError> {
        Ok(match self.now(own, &self.root, path).await? {
            Now::Nothing => true,
            Now::File(now) => now == id || list.is_placed(path, &now),
            Now::Other => false,
        })
    }

    /// The user may have put this file there with the rights of any other one.
    async fn restrict(&self, path: &Path, is_program: bool) -> Result<(), GitError> {
        let (root, path) = (self.root.clone(), path.to_path_buf());
        on_disk(move || {
            let file = open(&root)?.file(&path);
            let set = file.and_then(|file| file.set_permissions(rights(is_program)));
            set.map_err(|error| GitError::file(root.join(&path), &error))
        })
        .await
    }

    /// Deletes a copy that isn't named any more, if nobody has changed it and the original is
    /// there. Returns whether nothing is left.
    pub async fn drop(
        &self,
        own: &StandIn<'_>,
        list: &List,
        path: &Path,
        from: &Path,
    ) -> Result<bool, GitError> {
        if self.now(own, &self.root, path).await? == Now::Nothing {
            return Ok(true);
        }
        let original = from.join(path);
        let is_there = on_disk(move || Ok(original.is_file())).await?;
        if !is_there || !self.take(own, list, path).await? {
            return Ok(false);
        }
        let (root, old, path) = (self.root.clone(), self.old.clone(), path.to_path_buf());
        on_disk(move || {
            let dropped = open(&old)?.drop_file(&path);
            dropped.map_err(|error| GitError::file(old.join(&path), &error))?;
            open(&root)?.drop_empty(path.parent().unwrap_or(Path::new("")));
            Ok(true)
        })
        .await
    }

    /// Moves the file at this path away if it is an unchanged copy. Otherwise it stays, also if
    /// somebody changes it right now.
    async fn take(&self, own: &StandIn<'_>, list: &List, path: &Path) -> Result<bool, GitError> {
        let is_ours = |now: Now| matches!(now, Now::File(id) if list.is_placed(path, &id));
        if !is_ours(self.now(own, &self.root, path).await?) {
            return Ok(false);
        }
        let (root, old, file) = (self.root.clone(), self.old.clone(), path.to_path_buf());
        on_disk(move || {
            private_folder(&old)?;
            let moved = open(&root)?.take(&file, &open(&old)?);
            moved.map_err(|error| GitError::file(root.join(&file), &error))
        })
        .await?;
        // If it isn't, `tidy` puts it back.
        Ok(is_ours(self.now(own, &self.old, path).await?))
    }

    /// The copies that nobody has changed and whose originals in `from` are there.
    pub async fn unchanged(
        &self,
        own: &StandIn<'_>,
        from: &Path,
    ) -> Result<HashSet<PathBuf>, GitError> {
        let list = self.list().await?;
        let mut unchanged = HashSet::new();
        for path in list.placed() {
            let original = from.join(&path);
            let is_there = on_disk(move || Ok(original.is_file())).await?;
            let now = self.now(own, &self.root, &path).await?;
            if is_there && matches!(now, Now::File(id) if list.is_placed(&path, &id)) {
                unchanged.insert(path);
            }
        }
        Ok(unchanged)
    }

    /// The IDs that Git could give to the file at this path of the work folder, whoever has
    /// written it. Fails if there is one that can't be read.
    pub async fn ids_now(&self, own: &StandIn<'_>, path: &Path) -> Result<Vec<String>, GitError> {
        let (root, file) = (self.root.clone(), path.to_path_buf());
        let Some(file) = on_disk(move || file_at(&root, &file)).await? else {
            return Ok(Vec::new());
        };
        let other = other_form(own, &self.root, path).await?;
        let ids = [id_of(own, file).await?].into_iter().chain(other);
        Ok(ids.collect())
    }

    async fn now(&self, own: &StandIn<'_>, root: &Path, path: &Path) -> Result<Now, GitError> {
        let (root, path) = (root.to_path_buf(), path.to_path_buf());
        let found = on_disk(move || Ok(look(&root, &path))).await?;
        let file = match found {
            Ok(file) => file,
            Err(now) => return Ok(now),
        };
        Ok(Now::File(id_of(own, file).await?))
    }
}

/// The ID that Git gives to this file if a rule lets it save every end of a line as a plain
/// one. `None` if that changes nothing, or if it is larger than any copy.
pub(super) async fn other_form(
    own: &StandIn<'_>,
    root: &Path,
    path: &Path,
) -> Result<Option<String>, GitError> {
    let (root, path) = (root.to_path_buf(), path.to_path_buf());
    let text = on_disk(move || {
        let Some(file) = file_at(&root, &path)? else {
            return Ok(None);
        };
        with_plain_ends(file).map_err(|error| GitError::file(root.join(&path), &error))
    });
    match text.await? {
        Some(text) => id_of(own, text).await.map(Some),
        None => Ok(None),
    }
}

fn with_plain_ends(file: File) -> io::Result<Option<File>> {
    let mut text = Vec::new();
    file.take(MOST + 1).read_to_end(&mut text)?;
    let is_end = |at: usize| text[at..].starts_with(b"\r\n");
    let plain = (0..text.len()).filter(|at| !is_end(*at));
    let plain: Vec<u8> = plain.map(|at| text[at]).collect();
    if plain.len() == text.len() || text.len() as u64 > MOST {
        return Ok(None);
    }
    let mut file = nameless()?;
    file.write_all(&plain)?;
    file.rewind()?;
    Ok(Some(file))
}

/// Only in memory, since what gets into it may be a secret.
#[cfg(target_os = "linux")]
fn nameless() -> io::Result<File> {
    Ok(memfd_create("text", MemfdFlags::CLOEXEC)?.into())
}

/// Without files in memory, one that nobody can open by a name comes closest.
#[cfg(not(target_os = "linux"))]
fn nameless() -> io::Result<File> {
    tempfile::tempfile()
}

async fn id_of(own: &StandIn<'_>, file: File) -> Result<String, GitError> {
    let call = own.call(["hash-object", "--no-filters", "--stdin"]);
    let id = own.ask(&call.input(file).long()).await?;
    Ok(one_line(&id))
}

/// `None` if there is nothing, or something else than a file.
fn file_at(root: &Path, path: &Path) -> Result<Option<File>, GitError> {
    let here = open(root)?;
    let file = here.entry(path).and_then(|entry| {
        let file = entry.is_file.then(|| here.file(path));
        file.transpose()
    });
    match file {
        Err(error) if is_missing(&error) => Ok(None),
        file => file.map_err(|error| GitError::file(root.join(path), &error)),
    }
}

/// The file at this path, or what else is there.
fn look(root: &Path, path: &Path) -> Result<File, Now> {
    let found = Place::open(root).and_then(|here| {
        let entry = here.entry(path)?;
        let is_like_ours = entry.is_file && entry.size <= MOST;
        is_like_ours.then(|| here.file(path)).transpose()
    });
    match found {
        Ok(Some(file)) => Ok(file),
        Err(error) if is_missing(&error) => Err(Now::Nothing),
        Ok(None) | Err(_) => Err(Now::Other),
    }
}

pub(super) fn open(path: &Path) -> Result<Place, GitError> {
    Place::open(path).map_err(|error| GitError::file(path, &error))
}
