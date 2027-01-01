//! The folder in which the program of an agent keeps its login.
//!
//! A program renews its login by putting a new file in the place of the old one. A
//! single file in a sandbox can't be replaced like that, so the whole folder is
//! there, and the agent can change it. What it may not change, or what has to stay
//! for its next step, lies on top of it.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::symlink;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use zeroize::Zeroizing;

use super::places::{keep_apart, keep_plain, open, real};

/// What a program finds in the place of its own home. Nothing of the user's is
/// in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentHome {
    /// With the login. Shown at the same path. A folder with a pipe, socket or
    /// device in it is refused.
    pub folder: PathBuf,
    /// Files and folders of this agent alone, each shown under this name in
    /// the folder.
    pub own: Vec<(&'static str, PathBuf)>,
    /// Folders in it that are shown empty and can't be changed.
    pub empty: Vec<&'static str>,
    /// Files of ours, each shown under this name in the folder. They can't be
    /// changed.
    pub fixed: Vec<(&'static str, PathBuf)>,
    /// What else the program can read, at the same path. Those that don't exist
    /// are left out.
    pub reads: Vec<PathBuf>,
    /// Files of ours, each shown at this full path, which is not in the folder. They can't be
    /// changed.
    pub elsewhere: Vec<(PathBuf, PathBuf)>,
    /// An empty folder in which the program starts, instead of its work folder. For a program that
    /// would run what it finds there. Nothing around it can be changed, apart from what is shown
    /// in there.
    pub starts_in: Option<PathBuf>,
    /// The program gets these whatever they are called. None may be secret.
    pub variables: Vec<(String, String)>,
    /// The same for a login that the program takes in no other way. Its own user can read
    /// them, but no argument has them.
    pub secrets: Vec<HomeSecret>,
    /// As long as somebody has it, nobody tidies up the folder.
    pub lock: Option<HomeLock>,
}

/// A variable that nobody may see. It can't be printed by accident, and its memory is wiped in
/// the end.
#[derive(Clone, PartialEq, Eq)]
pub struct HomeSecret {
    pub name: &'static str,
    pub value: Zeroizing<String>,
}

impl fmt::Debug for HomeSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}=***", self.name)
    }
}

/// An open file that is locked.
#[derive(Clone, Debug)]
pub struct HomeLock(Arc<File>);

impl HomeLock {
    pub fn new(file: File) -> Self {
        Self(Arc::new(file))
    }

    /// As if all that have it had ended. Closing the file isn't enough beside other tests: a
    /// program that one of them just starts has a copy of it for a moment.
    #[cfg(any(test, feature = "testing"))]
    pub fn let_go(&self) -> std::io::Result<()> {
        self.0.unlock()
    }
}

/// Another one of the same file is another lock.
impl PartialEq for HomeLock {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for HomeLock {}

impl AgentHome {
    /// Only a folder with a login.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            own: Vec::new(),
            empty: Vec::new(),
            fixed: Vec::new(),
            reads: Vec::new(),
            elsewhere: Vec::new(),
            starts_in: None,
            variables: Vec::new(),
            secrets: Vec::new(),
            lock: None,
        }
    }

    /// The same with only what is there. `homes` are the home folders of the
    /// user, and `written` is what the agent can change besides.
    pub(super) fn check(&self, homes: &[PathBuf], written: &[&PathBuf]) -> Result<Self, String> {
        let folder = open(&self.folder, homes)?;
        keep_apart(&folder, written)?;
        keep_plain(&folder)?;
        let mut others = written.to_vec();
        others.push(&folder);
        let check = |name: &str, path: &Path| {
            let path = real(path, homes)?;
            keep_apart(&path, &others)?;
            keep_plain(&path)?;
            self.check_place(name, path.is_dir())
        };
        for (name, path) in &self.own {
            // No other agent has these, so another one can still start.
            let help = |why| format!("{why} Only a new conversation helps.");
            check(name, path).map_err(help)?;
        }
        for (name, path) in &self.fixed {
            check(name, path)?;
        }
        for name in &self.empty {
            self.check_place(name, true)?;
        }
        for (place, file) in &self.elsewhere {
            let file = real(file, homes)?;
            keep_apart(&file, &others)?;
            keep_apart(place, &others)?;
        }
        if let Some(place) = &self.starts_in {
            keep_apart(place, &others)?;
            let around = place
                .parent()
                .ok_or("nothing is around the empty folder.")?;
            keep_apart(around, written)?;
        }
        let mut reads = self.reads.clone();
        reads.retain(|path| path.exists());
        for path in &reads {
            let path = path.canonicalize();
            let path = path.map_err(|error| format!("a file can't be read: {}.", error.kind()))?;
            keep_apart(&path, &others)?;
            keep_plain(&path)?;
        }
        Ok(Self {
            reads,
            ..self.clone()
        })
    }

    /// Puts all in its place where nothing can be shown on top of something else. Only for a
    /// home that was made for this start, which no agent has seen yet.
    pub(super) fn lay_out(&self) -> Result<(), String> {
        if !self.elsewhere.is_empty() || self.starts_in.is_some() {
            return Err("this program can't run in the sandbox of macOS yet.".into());
        }
        let lay_out = || {
            for (name, own) in &self.own {
                let place = self.folder.join(name);
                // It never deletes what somebody has written.
                if place.is_dir() {
                    fs::remove_dir(&place)?;
                } else if place.metadata()?.len() == 0 {
                    fs::remove_file(&place)?;
                }
                symlink(own, &place)?;
            }
            for (name, file) in &self.fixed {
                fs::write(self.folder.join(name), fs::read(file)?)?;
            }
            for name in &self.empty {
                if fs::read_dir(self.folder.join(name))?.next().is_some() {
                    return Err(ErrorKind::DirectoryNotEmpty.into());
                }
            }
            Ok(())
        };
        lay_out().map_err(|error: io::Error| {
            format!("the home of the agent can't be prepared: {}.", error.kind())
        })
    }

    /// `bwrap` would follow a link in the place where it mounts something.
    fn check_place(&self, name: &str, is_folder: bool) -> Result<(), String> {
        let mut parts = Path::new(name).components();
        let is_name = matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(_)), None)
        );
        let place = self.folder.join(name);
        let data = place.symlink_metadata();
        let is_right = data.is_ok_and(|data| {
            let kind = data.file_type();
            if is_folder {
                kind.is_dir()
            } else {
                kind.is_file()
            }
        });
        if is_name && is_right {
            return Ok(());
        }
        Err(format!("nothing can be shown at {}.", place.display()))
    }

    /// Where something is shown for this agent alone, apart from what lies in its folder.
    pub(super) fn shown(&self) -> impl Iterator<Item = &Path> {
        let elsewhere = self.elsewhere.iter().map(|(place, _)| place);
        let reads = self.reads.iter().chain(elsewhere);
        std::iter::once(&self.folder)
            .chain(reads)
            .map(PathBuf::as_path)
    }

    /// All that the agent can change.
    pub(super) fn written(&self) -> impl Iterator<Item = &PathBuf> {
        let own = self.own.iter().map(|(_, path)| path);
        std::iter::once(&self.folder).chain(own)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn home(folder: &TempDir) -> AgentHome {
        let path = |name: &str| folder.path().join(name);
        for name in ["home/projects", "home/hooks", "own"] {
            fs::create_dir_all(path(name)).expect("create");
        }
        for name in ["home/history", "home/settings", "history"] {
            fs::write(path(name), "").expect("write");
        }
        fs::write(path("settings"), "ours").expect("write");
        AgentHome {
            own: vec![("projects", path("own")), ("history", path("history"))],
            empty: vec!["hooks"],
            fixed: vec![("settings", path("settings"))],
            ..AgentHome::new(path("home"))
        }
    }

    #[test]
    fn everything_is_in_its_place_without_mounts() {
        let folder = TempDir::new().expect("a folder");
        let home = home(&folder);

        home.lay_out().expect("should work");

        let link = |name: &str| fs::read_link(home.folder.join(name)).expect("a link");
        assert_eq!(link("projects"), folder.path().join("own"));
        assert_eq!(link("history"), folder.path().join("history"));
        let settings = home.folder.join("settings");
        assert!(settings.symlink_metadata().expect("there").is_file());
        assert_eq!(fs::read_to_string(settings).expect("read"), "ours");
    }

    #[test]
    fn nothing_that_somebody_wrote_is_deleted_or_used() {
        for name in ["projects/new", "history", "hooks/new"] {
            let folder = TempDir::new().expect("a folder");
            let home = home(&folder);
            let written = home.folder.join(name);
            fs::write(&written, "made up").expect("write");

            assert!(home.lay_out().is_err(), "{name}");
            assert_eq!(fs::read_to_string(written).expect("read"), "made up");
        }
    }

    #[test]
    fn a_home_with_files_elsewhere_is_refused() {
        let folder = TempDir::new().expect("a folder");
        let mut elsewhere = home(&folder);
        elsewhere.elsewhere = vec![("/etc/made-up".into(), folder.path().join("settings"))];
        assert!(elsewhere.lay_out().is_err());
        let mut starts = home(&folder);
        starts.starts_in = Some(folder.path().join("empty"));
        assert!(starts.lay_out().is_err());
    }
}
