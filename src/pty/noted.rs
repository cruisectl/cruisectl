//! Which agents run on macOS, written down so that a later engine knows it too.
//!
//! On Linux, the system tells which programs were shown a folder. macOS shows all of them the
//! same, so there is a note for each agent. Its first byte says how far the agent is, and only the
//! holder changes that: it gets the open file, which nobody else in the sandbox has. An agent that
//! has ended its holder may have left somebody behind, whom nobody can find any more. Its note
//! then never says that all have ended, and counts until the computer starts again.
//!
//! Each start of the computer has a folder of its own. So those from before are deleted without a
//! look, whatever another version has written there: no program lives longer.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use rustix::process::{Pid, Signal};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::family::Process;

/// Beside the temporary folders of the agents, where no agent sees it.
const FOLDER: &str = ".running";
/// No agent was started yet.
const NEW: u8 = b'n';
/// Something of the agent may run.
const STARTED: u8 = b's';
/// Nothing of it runs any more.
const ENDED: u8 = b'e';

/// What is known before the holder is there.
pub(super) struct ToNote {
    root: PathBuf,
    folders: Vec<PathBuf>,
}

impl ToNote {
    /// `temp` is the folder for temporary files of this agent, and `others` are the rest of
    /// those that it may use.
    pub fn new(temp: &Path, others: &[&Path]) -> io::Result<Self> {
        let temp = temp.canonicalize()?;
        let root = temp.parent().ok_or(ErrorKind::InvalidInput)?.to_path_buf();
        let mut folders = vec![temp];
        for other in others {
            folders.push(other.canonicalize()?);
        }
        Ok(Self { root, folders })
    }

    /// `holder` ends the agent.
    pub fn write(self, holder: Pid) -> io::Result<Note> {
        let holder = Process::of(holder).ok_or(ErrorKind::NotFound)?;
        let agent = Agent {
            holder: holder.id,
            start: holder.start,
            folders: self.folders,
        };
        let mut text = vec![NEW];
        serde_json::to_writer(&mut text, &agent)?;
        let folder = self.root.join(FOLDER).join(boot()?);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)?;
        let path = folder.join(Uuid::new_v4().simple().to_string());
        let mut options = OpenOptions::new();
        let options = options.read(true).write(true).create_new(true).mode(0o600);
        let file = options.open(&path)?;
        let mut note = Note { file, path };
        note.file.write_all(&text)?;
        Ok(note)
    }
}

/// The engine's side of a note. It is deleted with this if nothing of its agent runs any more.
pub(super) struct Note {
    file: File,
    path: PathBuf,
}

impl AsFd for Note {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}

impl Note {
    /// The holder has said that all have ended. On a full disk, it can't write that down.
    pub fn delete(self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Drop for Note {
    fn drop(&mut self) {
        let mut state = [STARTED];
        let read = self.file.read_exact_at(&mut state, 0);
        if read.is_ok() && state != [STARTED] {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// The holder's side of it.
pub(super) struct State(File);

impl From<OwnedFd> for State {
    fn from(file: OwnedFd) -> Self {
        Self(file.into())
    }
}

impl State {
    /// Has to be said before the agent starts.
    pub fn is_started(&self) -> io::Result<()> {
        self.0.write_all_at(&[STARTED], 0)
    }

    pub fn has_ended(&self) -> io::Result<()> {
        self.0.write_all_at(&[ENDED], 0)
    }
}

/// What is in a note after its first byte.
#[derive(Serialize, Deserialize)]
struct Agent {
    holder: i32,
    start: u64,
    folders: Vec<PathBuf>,
}

/// Leaves the note of an agent in this folder whose engine is gone. `temp` is its folder for
/// temporary files.
#[cfg(any(test, feature = "testing"))]
pub fn note_agent(temp: &Path, folder: &Path) -> io::Result<()> {
    let note = ToNote::new(temp, &[folder])?;
    let note = note.write(rustix::process::getpid())?;
    State::from(note.as_fd().try_clone_to_owned()?).is_started()
}

/// Whether something of an agent may still run that was given such a folder, by its real path.
/// `temps` is where the temporary folders of all agents are.
pub fn may_run(temps: &Path, is_meant: impl Fn(&Path) -> bool) -> io::Result<bool> {
    let left = left(temps)?;
    let mut folders = left.iter().flat_map(|agent| &agent.folders);
    Ok(folders.any(|folder| is_meant(folder)))
}

/// Lets the holders of earlier engines go on, if their agents have made them stand still. They
/// end by themselves then, with all that they hold.
pub fn wake_left(temps: &Path) -> io::Result<()> {
    for agent in left(temps)? {
        let holder = Pid::from_raw(agent.holder).and_then(Process::of);
        if let Some(holder) = holder.filter(|holder| holder.start == agent.start) {
            holder.send(Signal::CONT);
        }
    }
    Ok(())
}

/// Those of which something may run. The notes of those that have ended are deleted.
fn left(temps: &Path) -> io::Result<Vec<Agent>> {
    let Some(all) = entries(&temps.join(FOLDER))? else {
        return Ok(Vec::new());
    };
    let mut left = Vec::new();
    let now = temps.join(FOLDER).join(boot()?);
    for before in all.into_iter().filter(|folder| *folder != now) {
        let _ = fs::remove_dir_all(before);
    }
    let notes = entries(&now)?.unwrap_or_default();
    for note in notes {
        let text = match fs::read(&note) {
            Ok(text) => text,
            // It was deleted meanwhile.
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        // The one of an engine that has ended before the agent could start stays, which does no
        // harm. It can't be told from one whose agent is about to start.
        if let Some((&STARTED, agent)) = text.split_first() {
            left.push(serde_json::from_slice(agent)?);
        } else if text.first() == Some(&ENDED) {
            let _ = fs::remove_file(&note);
        }
    }
    Ok(left)
}

/// What is in this folder, if it is there.
fn entries(folder: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    match fs::read_dir(folder) {
        Ok(all) => {
            let paths = all.map(|entry| entry.map(|entry| entry.path()));
            paths.collect::<io::Result<_>>().map(Some)
        }
        // The second one means that something else is where a folder above it would be.
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Another one after each start of the computer. It is the name of a folder.
fn boot() -> io::Result<String> {
    #[cfg(target_os = "linux")]
    let said = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    #[cfg(not(target_os = "linux"))]
    let said = {
        let mut ask = std::process::Command::new("/usr/sbin/sysctl");
        let said = ask
            .args(["-n", "kern.bootsessionuuid"])
            .env_clear()
            .output()?;
        String::from_utf8_lossy(&said.stdout).into_owned()
    };
    let said = said.trim();
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    if said.is_empty() || !said.chars().all(is_plain) {
        return Err(io::Error::other(
            "the system doesn't tell when it has started",
        ));
    }
    Ok(said.into())
}

#[cfg(test)]
mod tests {
    use rustix::process::getpid;

    use super::*;

    struct Site {
        root: tempfile::TempDir,
        work: PathBuf,
    }

    impl Site {
        fn new() -> Self {
            let root = tempfile::tempdir().expect("a folder");
            let work = root.path().join("work");
            fs::create_dir_all(root.path().join("temps/one")).expect("folders");
            fs::create_dir(&work).expect("a folder");
            let work = work.canonicalize().expect("a path");
            Self { root, work }
        }

        fn temps(&self) -> PathBuf {
            self.root.path().join("temps")
        }

        fn note(&self) -> Note {
            let temp = self.temps().join("one");
            let note = ToNote::new(&temp, &[&self.work]).expect("real folders");
            note.write(getpid()).expect("should be written")
        }

        fn may_run(&self) -> bool {
            may_run(&self.temps(), |folder| folder == self.work).expect("should be read")
        }

        fn count(&self) -> usize {
            let folder = self
                .temps()
                .join(FOLDER)
                .join(boot().expect("should be told"));
            let notes = entries(&folder).expect("should be read");
            notes.expect("a folder").len()
        }
    }

    fn state_of(note: &Note) -> State {
        let file = note.as_fd().try_clone_to_owned().expect("the file");
        file.into()
    }

    #[test]
    fn nobody_runs_where_no_agent_was_ever_started() {
        assert!(!Site::new().may_run());
    }

    #[test]
    fn a_folder_is_in_use_from_the_start_of_the_agent_until_all_have_ended() {
        let site = Site::new();
        let note = site.note();
        let state = state_of(&note);
        assert!(!site.may_run());
        state.is_started().expect("should be written");
        assert!(site.may_run());
        let is_other = |folder: &Path| folder == Path::new("/other");
        assert!(!may_run(&site.temps(), is_other).expect("should be read"));
        state.has_ended().expect("should be written");
        assert!(!site.may_run());
        drop(note);
        assert_eq!(site.count(), 0);
    }

    #[test]
    fn a_note_outlives_an_engine_that_does_not_know_the_end() {
        let site = Site::new();
        let note = site.note();
        let state = state_of(&note);
        state.is_started().expect("should be written");
        drop(note);
        assert!(site.may_run());
        // The holder ends all, also without the engine.
        state.has_ended().expect("should be written");
        assert!(!site.may_run());
        assert_eq!(site.count(), 0);
    }

    #[test]
    fn a_note_goes_if_no_agent_was_started() {
        let site = Site::new();
        drop(site.note());
        assert_eq!(site.count(), 0);
    }

    #[test]
    fn a_note_goes_with_an_engine_that_has_heard_of_the_end() {
        let site = Site::new();
        let note = site.note();
        state_of(&note).is_started().expect("should be written");
        // The disk was full, so the note doesn't say it.
        note.delete();
        assert!(!site.may_run());
        assert_eq!(site.count(), 0);
    }

    /// Another version may have written what this one can't read.
    #[test]
    fn nothing_runs_any_more_after_a_new_start_of_the_computer() {
        let site = Site::new();
        let note = site.note();
        let before = site.temps().join(FOLDER).join("before");
        fs::create_dir(&before).expect("a folder");
        for (name, text) in [("started", "s{"), ("new", "n")] {
            fs::write(before.join(name), text).expect("write");
        }
        assert!(!site.may_run());
        assert!(!before.exists());
        state_of(&note).is_started().expect("should be written");
        assert!(site.may_run());
    }

    /// Whoever wants to start an agent hears more about that later.
    #[test]
    fn nothing_was_noted_where_no_folder_can_be() {
        let site = Site::new();
        fs::remove_dir_all(site.temps()).expect("delete");
        fs::write(site.temps(), "").expect("write");
        assert!(!site.may_run());
    }

    #[test]
    fn a_note_that_can_not_be_read_is_no_sign_that_nobody_runs() {
        let site = Site::new();
        let note = site.note();
        fs::write(&note.path, "s{").expect("write");
        assert!(may_run(&site.temps(), |_| false).is_err());
    }
}
