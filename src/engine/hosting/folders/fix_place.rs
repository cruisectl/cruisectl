//! Where a fix is: `fixes/<its ID>` in the data folder.
//!
//! It is there as a whole or not at all. To delete it takes a while, so before that it gets
//! another name. Otherwise, a fix without some of its files would look as if the agent had
//! deleted them.

use std::collections::BTreeSet;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{fmt, fs};

use uuid::Uuid;

use super::temp::TEMP;
use super::{quiet, without_stop};
use crate::domain::work::WorkId;
use crate::engine::create::on_disk;
use crate::engine::works::Failure;
use crate::files::replace;
use crate::git::delete_folder;
use crate::paths::create_private_dir;

const FIXES: &str = "fixes";
/// At the end of the name of one that is being deleted.
const DROPPED: &str = ".dropped";
/// A file in the place, with the number of the fix.
const NUMBER: &str = "number";
/// Before the number, in what a program finds in place of the name of a story.
const NAME: &str = "cruisectl-fix";

/// Two fixes never get the same number. No other engine uses this data folder.
static NUMBERS: Mutex<()> = Mutex::new(());
/// A deletion can go on although nobody waits for it any more. The next one would stumble over the
/// files that go away meanwhile.
pub(super) static DELETIONS: Mutex<()> = Mutex::new(());

#[derive(Clone)]
pub(super) struct FixPlace {
    fixes: PathBuf,
    id: WorkId,
}

#[derive(Debug)]
pub(super) enum NotDropped {
    /// By an agent or a terminal.
    InUse,
    /// Another disk is mounted in there, and its files would be deleted too.
    Mounted,
    Disk(io::Error),
}

impl From<io::Error> for NotDropped {
    fn from(error: io::Error) -> Self {
        Self::Disk(error)
    }
}

impl fmt::Display for NotDropped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse => f.write_str(&quiet::with_way_out(
                "The agent of this fix still runs, or a terminal is open in its folder. Close it \
                 first",
            )),
            Self::Mounted => {
                f.write_str("Something is mounted in the folder of this fix. Unmount it first")
            }
            Self::Disk(error) => write!(f, "The files of the fix can't be deleted: {error}"),
        }
    }
}

impl FixPlace {
    pub fn new(data_dir: &Path, id: WorkId) -> Self {
        Self {
            fixes: data_dir.join(FIXES),
            id,
        }
    }

    /// Its path, and the name for the programs in it.
    pub async fn find(&self) -> Result<(PathBuf, String), Failure> {
        let place = self.clone();
        let found = on_disk(move || {
            create_private_dir(&place.fixes)?;
            // The sandbox takes no path with a link in it, and shows this one to the programs.
            let fixes = place.fixes.canonicalize()?;
            let path = fixes.join(place.id.0.to_string());
            let name = name_of(&fixes, &path)?;
            Ok((path, name))
        });
        let found = found.await.map_err(|why| Failure {
            why: without_stop(&why),
            again: true,
        })?;
        found.map_err(|error: io::Error| Failure {
            why: format!("The folder for fixes can't be used: {error}"),
            again: true,
        })
    }

    /// Deletes all of it, and what is left of an earlier try. It is fine if nothing is there.
    pub fn drop(&self) -> Result<(), NotDropped> {
        let Some(fixes) = there(self.fixes.canonicalize())? else {
            return Ok(());
        };
        // Before it waits for other deletions. The engine doesn't wait for long, and this fix
        // would seem to be kept, only to go away later.
        self.rename(&fixes)?;
        let _one = lock(&DELETIONS);
        delete_rests(&fixes, self.id)
    }

    /// From then on, it is a rest.
    fn rename(&self, fixes: &Path) -> Result<(), NotDropped> {
        let path = fixes.join(self.id.0.to_string());
        let is_gone = || Ok::<_, io::Error>(there(fs::symlink_metadata(&path))?.is_none());
        if is_gone()? {
            return Ok(());
        }
        // Another name each time, so that a rest that can't be deleted is never in the way.
        let mut time = Uuid::new_v4().simple().to_string();
        time.truncate(8);
        let rest = fixes.join(format!("{}.{time}{DROPPED}", self.id.0));
        match check(&path).and_then(|()| Ok(fs::rename(&path, rest)?)) {
            // Somebody else dropped it at the same time.
            Err(_) if is_gone()? => Ok(()),
            renamed => renamed,
        }
    }
}

/// All that can be deleted. The error is the first one.
fn delete_rests(fixes: &Path, id: WorkId) -> Result<(), NotDropped> {
    let mut deleted = Ok(());
    for entry in fs::read_dir(fixes)? {
        let entry = entry?;
        let is_rest = entry.file_name().to_str().and_then(rest_of) == Some(id);
        if is_rest {
            deleted = deleted.and(delete(&entry.path()));
        }
    }
    deleted
}

/// All that `drop` could delete for these fixes: they are there, or a rest of them.
pub(super) fn all_in(data_dir: &Path) -> io::Result<Vec<Found>> {
    let fixes = data_dir.join(FIXES);
    let Some(entries) = there(fs::read_dir(&fixes))? else {
        return Ok(Vec::new());
    };
    let mut all = Vec::new();
    for entry in entries {
        let name = entry?.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let rest = rest_of(name);
        if let Some(id) = rest.or_else(|| id_of(name)) {
            let is_rest = rest.is_some();
            all.push(Found { id, is_rest });
        }
    }
    Ok(all)
}

pub(super) struct Found {
    pub id: WorkId,
    /// It was dropped, but not all of it could be deleted.
    pub is_rest: bool,
}

impl Found {
    pub fn delete(&self, data_dir: &Path) -> Result<(), NotDropped> {
        let place = FixPlace::new(data_dir, self.id);
        if !self.is_rest {
            return place.drop();
        }
        let _one = lock(&DELETIONS);
        match there(place.fixes.canonicalize())? {
            Some(fixes) => delete_rests(&fixes, self.id),
            None => Ok(()),
        }
    }
}

/// Unless somebody is still in there.
fn delete(rest: &Path) -> Result<(), NotDropped> {
    check(rest)?;
    Ok(delete_folder(rest)?)
}

fn check(path: &Path) -> Result<(), NotDropped> {
    if quiet::has_mount(path)? {
        return Err(NotDropped::Mounted);
    }
    // Both are in the folder with all data.
    let data_dir = path
        .ancestors()
        .nth(2)
        .ok_or_else(|| io::Error::from(ErrorKind::InvalidInput))?;
    if !quiet::is_quiet_within(path, &data_dir.join(TEMP))? || quiet::has_visitor(path)? {
        return Err(NotDropped::InUse);
    }
    Ok(())
}

/// A name of its own for each fix that is there, since `local_port` leads all of them to the same
/// database, and tests delete the one with their name. The lowest free number is taken, so there
/// are never more databases than there were fixes at the same time.
fn name_of(fixes: &Path, path: &Path) -> io::Result<String> {
    let _one = lock(&NUMBERS);
    // Nothing runs there yet, or not any more.
    if there(fs::metadata(path))?.is_none() {
        return Ok(NAME.into());
    }
    let number = match number_in(path)? {
        Some(number) => number,
        None => {
            let number = free_in(fixes)?;
            replace(&path.join(NUMBER), format!("{number}\n"))?;
            number
        }
    };
    Ok(format!("{NAME}-{number}"))
}

fn free_in(fixes: &Path) -> io::Result<u32> {
    let mut taken = BTreeSet::new();
    for entry in fs::read_dir(fixes)? {
        let entry = entry?;
        if entry.file_name().to_str().and_then(id_of).is_some() {
            taken.extend(number_in(&entry.path())?);
        }
    }
    let free = (1..u32::MAX).find(|number| !taken.contains(number));
    free.ok_or_else(|| io::Error::other("there are too many fixes"))
}

/// A damaged file is as none: the fix gets a new number.
fn number_in(path: &Path) -> io::Result<Option<u32>> {
    let text = there(fs::read(path.join(NUMBER)))?;
    Ok(text.and_then(|text| String::from_utf8(text).ok()?.trim().parse().ok()))
}

/// The fix that this was a part of. `None` if it isn't such a rest.
fn rest_of(name: &str) -> Option<WorkId> {
    let (id, _) = name.strip_suffix(DROPPED)?.split_once('.')?;
    id_of(id)
}

fn lock(what: &'static Mutex<()>) -> MutexGuard<'static, ()> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `None` if the folder isn't one of ours.
fn id_of(name: &str) -> Option<WorkId> {
    let id = Uuid::try_parse(name).ok()?;
    (id.to_string() == name).then_some(WorkId(id))
}

/// `None` if nothing is there.
fn there<T>(found: io::Result<T>) -> io::Result<Option<T>> {
    match found {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
