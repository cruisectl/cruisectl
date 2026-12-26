//! Files that Git ignores and that a work folder needs all the same, such as the settings
//! of tests.
//!
//! They often hold secrets, so:
//! - Only those that the user has named are copied, and only if Git ignores them on the
//!   main branch and in the work folder.
//! - They are never an object of Git, and no error or log has what is in them.
//! - A list in the user's Git folder, which no agent sees, tells what was copied. It has only
//!   the IDs that the contents would have in Git. So a copy that somebody has changed is
//!   known and stays as it is.
//!
//! An agent may have put links into the work folder. None of them is followed.

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use rustix::fs::OFlags;
use serde::{Deserialize, Serialize};

use super::blobs::one_line;
use super::error::GitError;
use super::files::{is_missing, on_disk, private_folder};
use super::fresh::raw_ids;
use super::private::is_private;
use super::refused::listed;
use super::repo::Commit;
use super::rules::{ignored_in, ignored_now};
use super::stand_in::StandIn;
use super::status::paths_in;
use super::tree::tip_of;
use super::walk::{self, Place};
use super::work_folder::{WorkFolder, WorkFolders};
use crate::files::replace;

/// In bytes, of one file.
const MOST: u64 = 5 * 1024 * 1024;
/// Of all files together, since they are in memory until each one is known to be fine.
const MOST_TOGETHER: u64 = 10 * MOST;
/// So much of a file tells whether there is a key in it.
const START: usize = 64 * 1024;
/// Both lie in the Git folder of the work folder.
const LIST: &str = "cruisectl-given.json";
const AREA: &str = "cruisectl-given";
const VERSION: u32 = 1;

/// What [`WorkFolders::give`] has done. Never has what is in the files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Given {
    /// All that were named. Whoever works in the folder can read them.
    pub files: Vec<GivenFile>,
    /// Copies from before that nobody names any more. They stay, because somebody has
    /// changed them or the original is gone.
    pub left: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GivenFile {
    /// In the repo.
    pub path: PathBuf,
    /// Its name or its content looks like a key or a login. It can hold a secret without
    /// that.
    pub may_be_secret: bool,
    /// Another file was there that isn't a copy of ours, or not any more. It stays.
    pub is_other: bool,
}

/// Why no file was copied, with all that are in the way.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct NotGiven(pub Vec<(PathBuf, WhyNot)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyNot {
    /// The path, or a link there, leads out of the repo or into its Git folder.
    Outside,
    Missing,
    /// Such as a folder.
    NoFile,
    TooLarge,
    /// It is part of the repo.
    Known,
    /// So it could get into a commit.
    NotIgnored,
    /// Something else than a file is there in the work folder.
    InTheWay,
}

impl WhyNot {
    const ALL: [Self; 7] = [
        Self::Outside,
        Self::Missing,
        Self::NoFile,
        Self::TooLarge,
        Self::Known,
        Self::NotIgnored,
        Self::InTheWay,
    ];

    fn sentence(self, files: &str) -> String {
        match self {
            Self::Outside => format!(
                "Outside of your folder of the repo, or in its Git folder: {files}. Name only \
                 files inside of it."
            ),
            Self::Missing => format!(
                "Missing in your folder of the repo: {files}. Create them there, or don't name \
                 them any more."
            ),
            Self::NoFile => format!("Not a file: {files}. Name each file on its own."),
            Self::TooLarge => format!(
                "Too large, since one file can have 5 MB and all together 50 MB: {files}. Name \
                 fewer or smaller files."
            ),
            Self::Known => format!(
                "Already in the repo: {files}. The work folder has them from there, so don't \
                 name them."
            ),
            Self::NotIgnored => format!(
                "Not ignored by Git, so they could get into a commit: {files}. Add them to \
                 .gitignore on the main branch and in the work folder."
            ),
            Self::InTheWay => format!(
                "In the work folder, something that isn't a file is in the way: {files}. Move \
                 it away."
            ),
        }
    }
}

impl fmt::Display for NotGiven {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("No file was copied into the work folder.")?;
        for why in WhyNot::ALL {
            let files = self.0.iter().filter(|(_, other)| *other == why);
            let files: Vec<&Path> = files.map(|(path, _)| path.as_path()).collect();
            if !files.is_empty() {
                write!(f, " {}", why.sentence(&listed(files.into_iter())))?;
            }
        }
        Ok(())
    }
}

impl WorkFolders {
    /// Copies the files with these names from the user's folder of the repo, `from`, into the
    /// work folder: all of them, or none if that is [`GitError::NotGiven`]. After any other
    /// error, some can be there, and the next call goes on.
    ///
    /// Copies that nobody has changed become like the original again, or go if they aren't
    /// named any more. All other files stay. No agent may be running.
    pub async fn give(
        &self,
        folder: &WorkFolder,
        from: &Path,
        names: &[String],
    ) -> Result<Given, GitError> {
        let _lock = self.enter(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let area = Area::new(folder);
        area.tidy().await?;
        let given = self.give_into(folder, &own, &area, from, names).await;
        // Also what was moved away by then is put back.
        area.tidy().await?;
        given
    }

    async fn give_into(
        &self,
        folder: &WorkFolder,
        own: &StandIn<'_>,
        area: &Area,
        from: &Path,
        names: &[String],
    ) -> Result<Given, GitError> {
        let mut list = area.list().await?;
        let (paths, mut not) = paths_of(names);
        for (path, why) in self.not_only_here(own, folder, &paths).await? {
            not.push((path, why));
        }
        let root = folder.path.clone();
        let new = area.new.clone();
        let originals = from.to_path_buf();
        let (paths, copies) = on_disk(move || {
            let here = open(&root)?;
            for path in &paths {
                if !not.iter().any(|(other, _)| other == path) && is_blocked(&here, &root, path)? {
                    not.push((path.clone(), WhyNot::InTheWay));
                }
            }
            private_folder(&new)?;
            let copies = copy_all(&originals, &paths, &open(&new)?, &new, not)?;
            Ok((paths, copies))
        })
        .await?;
        let whole: Vec<PathBuf> = copies
            .iter()
            .map(|copy| area.new.join(&copy.path))
            .collect();
        let ids = raw_ids(own, &whole).await?;
        for (copy, id) in copies.iter().zip(&ids) {
            list.add(&copy.path, id);
        }
        // First, so that no copy is ever there without being on it.
        area.save(&list).await?;
        let mut given = Given::default();
        for (copy, id) in copies.into_iter().zip(ids) {
            let is_ours = area.put(own, &list, &copy.path, &id).await?;
            let may_be_secret = copy.may_be_secret || {
                let (root, path) = (folder.path.clone(), copy.path.clone());
                !is_ours && on_disk(move || Ok(looks_private(&root, &path))).await?
            };
            given.files.push(GivenFile {
                path: copy.path,
                may_be_secret,
                is_other: !is_ours,
            });
        }
        let mut old: Vec<PathBuf> = list.files.keys().map(PathBuf::from).collect();
        old.retain(|path| !paths.contains(path));
        // What is part of the repo by now would be deleted there with the next commit.
        let tip = tip_of(own, folder).await?;
        let known = known_to_git(own, &[&tip], &old).await?;
        for path in old.into_iter().filter(|path| !known.contains(path)) {
            if !area.drop(own, &list, &path, from).await? {
                given.left.push(path);
            }
        }
        Ok(given)
    }

    /// Those that a commit could take, or that are in one already.
    async fn not_only_here(
        &self,
        own: &StandIn<'_>,
        folder: &WorkFolder,
        paths: &[PathBuf],
    ) -> Result<Vec<(PathBuf, WhyNot)>, GitError> {
        if paths.is_empty() {
            // Then nobody has to know main.
            return Ok(Vec::new());
        }
        let main = self.store.tip(&self.store.repo().default_branch).await?;
        let name = &self.store.repo().default_branch;
        let main = main.ok_or_else(|| GitError::NoCommit(name.clone()))?;
        let tip = tip_of(own, folder).await?;
        let known = known_to_git(own, &[&main, &tip], paths).await?;
        let on_main = ignored_in(own, &[&main], paths).await?;
        let here = ignored_now(own, &main, paths).await?;
        let why = |path: &PathBuf| {
            if known.contains(path) {
                Some(WhyNot::Known)
            } else if on_main.contains(path) && here.contains(path) {
                None
            } else {
                Some(WhyNot::NotIgnored)
            }
        };
        let not = paths
            .iter()
            .filter_map(|path| Some((path.clone(), why(path)?)));
        Ok(not.collect())
    }
}

/// The same for a folder that nobody ever commits from, such as one of
/// [`WorkFolders::copy`]. Files that are there already stay.
pub async fn give_copy(copy: &Path, from: &Path, names: &[String]) -> Result<Given, GitError> {
    let (paths, mut not) = paths_of(names);
    let (root, from) = (copy.to_path_buf(), from.to_path_buf());
    on_disk(move || {
        let here = open(&root)?;
        let mut others = Vec::new();
        for path in &paths {
            if is_blocked(&here, &root, path)? {
                not.push((path.clone(), WhyNot::InTheWay));
            } else if here.has(path) {
                others.push(path.clone());
            }
        }
        let new: Vec<PathBuf> = paths
            .iter()
            .filter(|path| !others.contains(path))
            .cloned()
            .collect();
        let copies = copy_all(&from, &new, &here, &root, not)?;
        let copies = copies.into_iter().map(|copy| GivenFile {
            path: copy.path,
            may_be_secret: copy.may_be_secret,
            is_other: false,
        });
        let others = others.into_iter().map(|path| GivenFile {
            may_be_secret: looks_private(&root, &path),
            path,
            is_other: true,
        });
        Ok(Given {
            files: copies.chain(others).collect(),
            left: Vec::new(),
        })
    })
    .await
}

struct Copy {
    path: PathBuf,
    may_be_secret: bool,
}

/// The names as paths, each once, and those that can't be in a repo.
fn paths_of(names: &[String]) -> (Vec<PathBuf>, Vec<(PathBuf, WhyNot)>) {
    let (mut paths, mut not) = (Vec::new(), Vec::new());
    for name in names {
        let parts = Path::new(name)
            .components()
            .filter(|part| *part != Component::CurDir);
        let path: PathBuf = parts.clone().collect();
        let is_plain = parts
            .clone()
            .all(|part| matches!(part, Component::Normal(_)));
        if !is_plain || path.as_os_str().is_empty() || has_git(&path) {
            not.push((PathBuf::from(name), WhyNot::Outside));
        } else if !paths.contains(&path) {
            paths.push(path);
        }
    }
    (paths, not)
}

fn has_git(path: &Path) -> bool {
    path.iter().any(|part| part.eq_ignore_ascii_case(".git"))
}

/// Those that are in one of these commits, or that Git was told to take into the next one.
async fn known_to_git(
    own: &StandIn<'_>,
    commits: &[&Commit],
    paths: &[PathBuf],
) -> Result<HashSet<PathBuf>, GitError> {
    let mut known = HashSet::new();
    if paths.is_empty() {
        // Git would name all files.
        return Ok(known);
    }
    let trees = commits
        .iter()
        .map(|commit| own.words(&["ls-tree", "-z", "--name-only", commit.as_str()]));
    let index = own.words(&["ls-files", "-z", "--cached", "--"]);
    for call in trees.chain([index]) {
        let call = paths.iter().fold(call, |call, path| {
            // No sign in a name is a pattern.
            let mut word = OsString::from(":(literal)");
            word.push(path);
            call.path(word)
        });
        known.extend(paths_in(&own.ask(&call.long()).await?));
    }
    Ok(known)
}

fn open(path: &Path) -> Result<Place, GitError> {
    Place::open(path).map_err(|error| GitError::file(path, &error))
}

/// Whether no file can be at this path, since something else is there or above.
fn is_blocked(here: &Place, root: &Path, path: &Path) -> Result<bool, GitError> {
    let mut way: Vec<&Path> = path
        .ancestors()
        .filter(|part| !part.as_os_str().is_empty())
        .collect();
    // From the top, or a link would only be an error of what is below.
    way.reverse();
    for part in way {
        match here.entry(part) {
            Ok(entry) if part == path => return Ok(!entry.is_file),
            Ok(entry) if entry.is_folder => {}
            Ok(_) => return Ok(true),
            Err(error) if is_missing(&error) => return Ok(false),
            Err(error) => return Err(GitError::file(root.join(part), &error)),
        }
    }
    Ok(false)
}

/// Copies these files to the same paths in `to`, unless one of them, or one in `not`, can't
/// be copied. `place` is where `to` is.
fn copy_all(
    from: &Path,
    paths: &[PathBuf],
    to: &Place,
    place: &Path,
    mut not: Vec<(PathBuf, WhyNot)>,
) -> Result<Vec<Copy>, GitError> {
    let root = from
        .canonicalize()
        .map_err(|error| GitError::file(from, &error))?;
    let mut originals = Vec::new();
    let mut size = 0;
    for path in paths {
        if not.iter().any(|(other, _)| other == path) {
            continue;
        }
        match find(&root, path)? {
            Ok(original) if size + original.text.len() as u64 <= MOST_TOGETHER => {
                size += original.text.len() as u64;
                originals.push((path, original));
            }
            Ok(_) => not.push((path.clone(), WhyNot::TooLarge)),
            Err(why) => not.push((path.clone(), why)),
        }
    }
    if !not.is_empty() {
        return Err(NotGiven(not).into());
    }
    let copies = originals.into_iter().map(|(path, original)| {
        let start = &original.text[..original.text.len().min(START)];
        let may_be_secret = is_private(path, start);
        let written = write(to, path, &original);
        written.map_err(|error| GitError::file(place.join(path), &error))?;
        Ok(Copy {
            path: path.clone(),
            may_be_secret,
        })
    });
    copies.collect()
}

struct Original {
    text: Vec<u8>,
    is_program: bool,
}

/// Reads a file in the user's folder of the repo, whose real path is `root`.
fn find(root: &Path, path: &Path) -> Result<Result<Original, WhyNot>, GitError> {
    let whole = root.join(path);
    let failed = |error: &io::Error| GitError::file(&whole, error);
    let real = match whole.canonicalize() {
        Ok(real) => real,
        Err(error) if is_missing(&error) => return Ok(Err(WhyNot::Missing)),
        Err(error) => return Err(failed(&error)),
    };
    if !real.strip_prefix(root).is_ok_and(|inside| !has_git(inside)) {
        return Ok(Err(WhyNot::Outside));
    }
    let data = real.symlink_metadata().map_err(|error| failed(&error))?;
    if !data.is_file() {
        return Ok(Err(WhyNot::NoFile));
    }
    // A pipe that is there by now would let us wait forever.
    let flags = i32::try_from((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits()).unwrap_or(0);
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(&real);
    let mut text = Vec::new();
    let read = file.and_then(|file| file.take(MOST + 1).read_to_end(&mut text));
    read.map_err(|error| failed(&error))?;
    if text.len() as u64 > MOST {
        return Ok(Err(WhyNot::TooLarge));
    }
    let is_program = data.permissions().mode() & 0o100 != 0;
    Ok(Ok(Original { text, is_program }))
}

/// Writes a new file that only the user can read.
fn write(to: &Place, path: &Path, original: &Original) -> io::Result<()> {
    let mut file = to.create(path)?;
    let mode = if original.is_program { 0o700 } else { 0o600 };
    file.set_permissions(fs::Permissions::from_mode(mode))?;
    file.write_all(&original.text)?;
    // Half a copy after a power cut would look like one that somebody has changed.
    file.sync_all()
}

/// Also if nobody can read it.
fn looks_private(root: &Path, path: &Path) -> bool {
    let start = Place::open(root).and_then(|here| here.start_of(path, START));
    start.map_or(true, |start| is_private(path, &start))
}

/// What was copied into a work folder so far.
#[derive(Default, Serialize, Deserialize)]
struct List {
    version: u32,
    /// By the path, the IDs of all contents that we have copied there.
    files: BTreeMap<String, Vec<String>>,
}

impl List {
    fn add(&mut self, path: &Path, id: &str) {
        // The names were text, so nothing gets lost.
        let ids = self
            .files
            .entry(path.to_string_lossy().into_owned())
            .or_default();
        if !ids.iter().any(|known| known == id) {
            ids.push(id.into());
        }
    }

    fn has(&self, path: &Path, id: &str) -> bool {
        let ids = path.to_str().and_then(|path| self.files.get(path));
        ids.is_some_and(|ids| ids.iter().any(|known| known == id))
    }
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
struct Area {
    root: PathBuf,
    list: PathBuf,
    all: PathBuf,
    new: PathBuf,
    old: PathBuf,
}

impl Area {
    fn new(folder: &WorkFolder) -> Self {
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
    async fn list(&self) -> Result<List, GitError> {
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

    async fn save(&self, list: &List) -> Result<(), GitError> {
        if list.files.is_empty() {
            return Ok(());
        }
        let file = self.list.clone();
        let text = serde_json::to_vec(list).map_err(|error| GitError::Failed(error.to_string()))?;
        on_disk(move || replace(&file, text).map_err(|error| GitError::file(&file, &error))).await
    }

    /// Puts back what was moved away without a new file in its place, and deletes the rest.
    async fn tidy(&self) -> Result<(), GitError> {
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
    async fn put(
        &self,
        own: &StandIn<'_>,
        list: &List,
        path: &Path,
        id: &str,
    ) -> Result<bool, GitError> {
        match self.now(own, &self.root, path).await? {
            Now::File(now) if now == id => return Ok(true),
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

    /// Deletes a copy that isn't named any more, if nobody has changed it and the original is
    /// there. Returns whether nothing is left.
    async fn drop(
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
        let is_ours = |now: Now| matches!(now, Now::File(id) if list.has(path, &id));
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

    async fn now(&self, own: &StandIn<'_>, root: &Path, path: &Path) -> Result<Now, GitError> {
        let (root, path) = (root.to_path_buf(), path.to_path_buf());
        let found = on_disk(move || Ok(look(&root, &path))).await?;
        let file = match found {
            Ok(file) => file,
            Err(now) => return Ok(now),
        };
        let call = own.call(["hash-object", "--no-filters", "--stdin"]);
        let id = own.ask(&call.input(file).long()).await?;
        Ok(Now::File(one_line(&id)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_nobody_can_read_may_be_secret() {
        let folder = tempfile::tempdir().expect("a folder");
        assert!(looks_private(folder.path(), Path::new("run.log")));
        fs::write(folder.path().join("run.log"), "log\n").expect("write");
        assert!(!looks_private(folder.path(), Path::new("run.log")));
    }
}
