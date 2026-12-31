//! Looks at the files of a work folder without following a single link.
//!
//! An agent can change them at the same time. So each folder is opened from the
//! one above it, and never by a path that could lead elsewhere by now.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read};
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use jiff::Timestamp;
use rustix::fs::{
    AtFlags, CWD, Dir, FileType, Mode, OFlags, Stat, chmodat, fchmod, openat, readlinkat, renameat,
    statat, unlinkat,
};
use rustix::io::Errno;
use uuid::Uuid;

/// Far deeper than any real folder, and fewer than the files one may open.
const DEEPEST: usize = 200;

/// Git itself can't use longer paths.
const LONGEST: usize = 3000;

/// Opens a folder that is only on the way, if possible also one that can't be read.
#[cfg(target_os = "linux")]
const ON_THE_WAY: OFlags = OFlags::PATH;
#[cfg(not(target_os = "linux"))]
const ON_THE_WAY: OFlags = OFlags::RDONLY;

/// Folders that a walk didn't go into.
#[derive(Debug, Default)]
pub(super) struct Unseen {
    /// The user has no right to read them.
    pub closed: Vec<PathBuf>,
    pub too_deep: Vec<PathBuf>,
}

/// Something else is mounted here, such as another disk or a folder from elsewhere. What is in
/// it doesn't belong to the folder that is looked at.
#[derive(Debug, thiserror::Error)]
#[error("something else is mounted at {}", .0.display())]
pub(super) struct Mounted(pub PathBuf);

type Visit<'a> = &'a mut dyn FnMut(&Path, &[(OsString, FileType)]) -> bool;

/// An open folder.
pub(super) struct Place(pub(super) OwnedFd);

/// One entry, relative to where the walk began.
pub(super) struct Entry {
    pub path: PathBuf,
    pub is_folder: bool,
    /// Neither a link nor something else.
    pub is_file: bool,
    pub is_link: bool,
    mode: Mode,
    /// In bytes.
    pub size: u64,
    /// When it was last changed in any way. Unlike the usual time, nobody can
    /// set this one.
    pub changed: Option<Timestamp>,
}

impl Entry {
    /// Whether its owner may run it.
    pub fn is_program(&self) -> bool {
        self.mode.contains(Mode::XUSR)
    }

    /// As Git writes it. Empty for all that is neither a file nor a link.
    pub fn kind(&self) -> &'static str {
        match self {
            Self { is_link: true, .. } => "120000",
            Self { is_file: false, .. } => "",
            file if file.is_program() => "100755",
            _ => "100644",
        }
    }
}

/// Says which file this is and when somebody last wrote to it. It stays the
/// same when the file is moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    kind: &'static str,
    file: i128,
    size: u64,
    written: (i128, i128),
}

impl Stamp {
    pub fn kind(&self) -> &'static str {
        self.kind
    }
}

impl Place {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::enter(CWD, path.as_os_str())
    }

    fn enter(from: impl std::os::fd::AsFd, name: &OsStr) -> io::Result<Self> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(Self(openat(from, name, flags, Mode::empty())?))
    }

    /// The folder at this path below. A link on the way is an error.
    pub fn below(&self, path: &Path) -> io::Result<Self> {
        let mut place = Self(self.0.try_clone()?);
        for part in path.components() {
            let Component::Normal(name) = part else {
                return Err(io::ErrorKind::InvalidInput.into());
            };
            place = Self::enter(&place.0, name)?;
        }
        Ok(place)
    }

    fn look_at(&self, name: &OsStr) -> io::Result<Stat> {
        Ok(statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW)?)
    }

    pub fn entry(&self, path: &Path) -> io::Result<Entry> {
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let folder = self.below(path.parent().unwrap_or(Path::new("")))?;
        Ok(entry(path.to_path_buf(), &folder.look_at(name)?))
    }

    pub fn stamp(&self, path: &Path) -> io::Result<Stamp> {
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let folder = self.below(path.parent().unwrap_or(Path::new("")))?;
        let facts = folder.look_at(name)?;
        let entry = entry(path.to_path_buf(), &facts);
        Ok(Stamp {
            kind: entry.kind(),
            file: i128::from(facts.st_ino),
            size: entry.size,
            written: (i128::from(facts.st_mtime), i128::from(facts.st_mtime_nsec)),
        })
    }

    /// What Git would save: the bytes of a file, or where a link leads to.
    pub fn content(&self, path: &Path) -> io::Result<Box<dyn Read>> {
        if !self.entry(path)?.is_link {
            return Ok(Box::new(self.file(path)?));
        }
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let folder = self.below(path.parent().unwrap_or(Path::new("")))?;
        let target = readlinkat(&folder.0, name, Vec::new())?;
        Ok(Box::new(io::Cursor::new(target.into_bytes())))
    }

    /// The first bytes of a file.
    pub fn start_of(&self, path: &Path, most: usize) -> io::Result<Vec<u8>> {
        let mut start = Vec::new();
        self.file(path)?.take(most as u64).read_to_end(&mut start)?;
        Ok(start)
    }

    pub fn file(&self, path: &Path) -> io::Result<fs::File> {
        let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let folder = self.below(path.parent().unwrap_or(Path::new("")))?;
        // A pipe that was put there by now would let us wait forever.
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = openat(&folder.0, name, flags, Mode::empty())?;
        Ok(fs::File::from(file))
    }

    /// Whether something is there. If that can't be found out, it counts.
    pub fn has(&self, path: &Path) -> bool {
        let is_missing = |error: &io::Error| {
            let kinds = [io::ErrorKind::NotFound, io::ErrorKind::NotADirectory];
            kinds.contains(&error.kind())
        };
        !matches!(self.entry(path), Err(error) if is_missing(&error))
    }

    pub fn names(&self) -> io::Result<Vec<OsString>> {
        let mut names = Vec::new();
        for entry in Dir::read_from(&self.0)? {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name != "." && name != ".." {
                names.push(name.to_os_string());
            }
        }
        Ok(names)
    }

    /// Names with their kinds, which most systems tell without a look at each.
    fn kinds(&self) -> io::Result<Vec<(OsString, FileType)>> {
        let mut kinds = Vec::new();
        for entry in Dir::read_from(&self.0)? {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "." || name == ".." {
                continue;
            }
            let kind = match entry.file_type() {
                FileType::Unknown => FileType::from_raw_mode(self.look_at(name)?.st_mode),
                kind => kind,
            };
            kinds.push((name.to_os_string(), kind));
        }
        Ok(kinds)
    }

    /// Shows each folder with what is in it, this one first with an empty path.
    /// `visit` says whether to go on below. Much faster than `walk`. An agent
    /// may be at work, so a folder that is gone again is no error.
    pub fn walk_folders(&self, visit: Visit<'_>) -> io::Result<Unseen> {
        let mut unseen = Unseen::default();
        self.folders_from(Path::new(""), &self.kinds()?, &mut unseen, visit)?;
        Ok(unseen)
    }

    fn folders_from(
        &self,
        path: &Path,
        kinds: &[(OsString, FileType)],
        unseen: &mut Unseen,
        visit: Visit<'_>,
    ) -> io::Result<()> {
        if !visit(path, kinds) {
            return Ok(());
        }
        for (name, _) in kinds.iter().filter(|(_, kind)| kind.is_dir()) {
            let path = path.join(name);
            if is_too_deep(&path) {
                unseen.too_deep.push(path);
                continue;
            }
            let folder = Self::enter(&self.0, name);
            match folder.and_then(|folder| Ok((folder.kinds()?, folder))) {
                Ok((kinds, folder)) => folder.folders_from(&path, &kinds, unseen, visit)?,
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    unseen.closed.push(path);
                }
                Err(error) if is_gone(&error) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// Shows everything below, each folder before what is in it, but nothing in
    /// folders that are too deep.
    pub fn walk(&self, visit: &mut dyn FnMut(&Entry)) -> io::Result<()> {
        self.walk_from(Path::new(""), visit)
    }

    fn walk_from(&self, path: &Path, visit: &mut dyn FnMut(&Entry)) -> io::Result<()> {
        for name in self.names()? {
            let entry = entry(path.join(&name), &self.look_at(&name)?);
            visit(&entry);
            if entry.is_folder && !is_too_deep(&entry.path) {
                Self::enter(&self.0, &name)?.walk_from(&entry.path, visit)?;
            }
        }
        Ok(())
    }

    /// Whether this is true for anything below, however deep it is. Fails if something
    /// can't be read before that, or if something else is mounted there.
    pub fn has_any(self, is_it: &mut dyn FnMut(&Entry) -> bool) -> io::Result<bool> {
        let mount = mount_of(&self.0)?;
        // Only so many folders can be open, so what is too deep comes later.
        let mut later = vec![(PathBuf::new(), self)];
        while let Some((path, place)) = later.pop() {
            if place.has_any_from(&path, (0, mount), &mut later, is_it)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn has_any_from(
        &self,
        path: &Path,
        (depth, mount): (usize, u64),
        later: &mut Vec<(PathBuf, Self)>,
        is_it: &mut dyn FnMut(&Entry) -> bool,
    ) -> io::Result<bool> {
        for name in self.names()? {
            let entry = entry(path.join(&name), &self.look_at(&name)?);
            if is_it(&entry) {
                return Ok(true);
            }
            if !entry.is_folder {
                continue;
            }
            let folder = Self::enter(&self.0, &name)?;
            check_mount(&folder.0, mount, &entry.path)?;
            if depth >= DEEPEST {
                later.push((entry.path, folder));
            } else if folder.has_any_from(&entry.path, (depth + 1, mount), later, is_it)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Deletes all that is in here, but nothing in another mount. What is too deep moves up to
    /// `root` first, since only so many folders can be open.
    fn empty(&self, root: &Self, path: &Path, (depth, mount): (usize, u64)) -> io::Result<()> {
        for (name, kind) in self.kinds()? {
            if !kind.is_dir() {
                unlinkat(&self.0, &name, AtFlags::empty())?;
                continue;
            }
            let path = path.join(&name);
            let folder = self.open_up(&name, mount, &path)?;
            if depth >= DEEPEST {
                renameat(&self.0, &name, &root.0, Uuid::new_v4().to_string())?;
                continue;
            }
            folder.empty(root, &path, (depth + 1, mount))?;
            unlinkat(&self.0, &name, AtFlags::REMOVEDIR)?;
        }
        Ok(())
    }

    /// Gives its owner all rights to a folder in here that is closed. An agent
    /// could put a link in its place at any time, and that isn't followed.
    #[cfg(target_os = "linux")]
    fn let_owner_in(&self, name: &OsStr, mount: u64, path: &Path) -> io::Result<()> {
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let folder = openat(&self.0, name, flags, Mode::empty())?;
        check_mount(&folder, mount, path)?;
        // Such a handle can't change the rights itself. This path leads to what it
        // holds, whatever has the name by now.
        let held = format!("/proc/self/fd/{}", folder.as_raw_fd());
        Ok(chmodat(CWD, held, Mode::RWXU, AtFlags::empty())?)
    }

    #[cfg(not(target_os = "linux"))]
    fn let_owner_in(&self, name: &OsStr, _: u64, _: &Path) -> io::Result<()> {
        let flags = AtFlags::SYMLINK_NOFOLLOW;
        Ok(chmodat(&self.0, name, Mode::RWXU, flags)?)
    }

    /// Some tools take away the right to change their folders. `path` is only for the error.
    fn open_up(&self, name: &OsStr, mount: u64, path: &Path) -> io::Result<Self> {
        let folder = match Self::enter(&self.0, name) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                self.let_owner_in(name, mount, path)?;
                Self::enter(&self.0, name)?
            }
            folder => folder?,
        };
        check_mount(&folder.0, mount, path)?;
        fchmod(&folder.0, Mode::RWXU)?;
        Ok(folder)
    }
}

fn is_too_deep(path: &Path) -> bool {
    path.as_os_str().len() > LONGEST || path.components().count() > DEEPEST
}

/// Also if something else, such as a link, is there by now.
fn is_gone(error: &io::Error) -> bool {
    let kinds = [io::ErrorKind::NotFound, io::ErrorKind::NotADirectory];
    kinds.contains(&error.kind()) || error.raw_os_error() == Some(Errno::LOOP.raw_os_error())
}

fn entry(path: PathBuf, metadata: &Stat) -> Entry {
    let part = i32::try_from(metadata.st_ctime_nsec).unwrap_or(0);
    Entry {
        path,
        is_folder: FileType::from_raw_mode(metadata.st_mode).is_dir(),
        is_file: FileType::from_raw_mode(metadata.st_mode).is_file(),
        is_link: FileType::from_raw_mode(metadata.st_mode).is_symlink(),
        mode: Mode::from_raw_mode(metadata.st_mode),
        size: u64::try_from(metadata.st_size).unwrap_or(0),
        changed: Timestamp::new(metadata.st_ctime, part).ok(),
    }
}

/// Says which mount an open folder belongs to. The number of the disk doesn't tell, since a
/// folder can be mounted at another place of the same disk.
#[cfg(target_os = "linux")]
fn mount_of(folder: &OwnedFd) -> io::Result<u64> {
    let facts = fs::read_to_string(format!("/proc/self/fdinfo/{}", folder.as_raw_fd()))?;
    let number = facts.lines().find_map(|line| line.strip_prefix("mnt_id:"));
    let number = number.and_then(|number| number.trim().parse().ok());
    number.ok_or_else(|| io::ErrorKind::InvalidData.into())
}

#[cfg(not(target_os = "linux"))]
fn mount_of(folder: &OwnedFd) -> io::Result<u64> {
    let number = u64::try_from(rustix::fs::fstat(folder)?.st_dev);
    number.map_err(|_| io::ErrorKind::InvalidData.into())
}

fn check_mount(folder: &OwnedFd, mount: u64, path: &Path) -> io::Result<()> {
    if mount_of(folder)? == mount {
        return Ok(());
    }
    let mounted = Mounted(path.to_path_buf());
    Err(io::Error::new(io::ErrorKind::CrossesDevices, mounted))
}

/// Deletes a folder, but nothing that its links lead to and nothing that is mounted in it.
/// Then the rest stays, and this is an error.
pub(crate) fn delete(folder: &Path) -> io::Result<()> {
    let name = folder.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let above = folder.parent().filter(|above| *above != Path::new(""));
    let flags = ON_THE_WAY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let above = openat(CWD, above.unwrap_or(Path::new(".")), flags, Mode::empty());
    let place = above.map_err(io::Error::from).and_then(|above| {
        let mount = mount_of(&above)?;
        // Whoever had it may have closed it.
        Ok((Place(above).open_up(name, mount, Path::new(""))?, mount))
    });
    let (place, mount) = match place {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        place => place?,
    };
    // Folders that came from far below are there after the first round.
    while !place.kinds()?.is_empty() {
        place.empty(&place, Path::new(""), (0, mount))?;
    }
    fs::remove_dir(folder)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    #[test]
    fn a_link_changes_no_rights_elsewhere() {
        let temp = tempfile::tempdir().expect("temp dir");
        let make = |name: &str| {
            let folder = temp.path().join(name);
            fs::create_dir(&folder).expect("create");
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).expect("chmod");
            folder
        };
        let mode = |folder: &Path| {
            let data = folder.symlink_metadata().expect("a folder");
            data.permissions().mode() & 0o777
        };
        let (closed, elsewhere) = (make("closed"), make("elsewhere"));
        symlink(&elsewhere, temp.path().join("link")).expect("link");
        let place = Place::open(temp.path()).expect("a folder");
        let mount = mount_of(&place.0).expect("a mount");
        let let_in = |name: &str| place.let_owner_in(OsStr::new(name), mount, Path::new(name));
        let _ = let_in("link");
        assert_eq!(mode(&elsewhere), 0);
        let_in("closed").expect("chmod");
        assert_eq!(mode(&closed), 0o700);
    }
}
