//! Ends all that an agent has started, also if it takes too much memory, where the system has
//! nothing for that, as macOS.
//!
//! This program starts first in the sandbox, and the agent is its child. **A mistake here
//! could end other programs of the user.** Two things keep it from that, and neither needs the
//! other: [`Ours`] only picks programs of the agent, and the sandbox refuses signals to all
//! outside. The holder makes sure of the second one by asking for the engine, which has started
//! it.
//!
//! The engine holds the other end of a socket. When that closes, also because the engine
//! has crashed, everything ends.

pub(super) mod ours;

use std::ffi::OsString;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{Signal, getpid, getppid, getsid, kill_process, test_kill_process};
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};

use self::ours::{Found, Ours};

/// What the engine says first, and what the holder says when nobody is left.
const HELLO: u8 = b'h';
const ENDED: u8 = b'e';
/// What it says when it ends them because of their memory.
const FULL: u8 = b'm';
/// New programs can start while the others end.
const MOST_TIME: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(10);
/// How often the memory is counted. That takes some 10 ms.
const COUNTS_EACH: Duration = Duration::from_secs(1);

/// Runs the command until it ends or the engine is gone, ends all others in the sandbox, and
/// gives the code with which this program should end.
pub(super) fn hold(socket: &Path, command: &[OsString]) -> io::Result<i32> {
    let (program, arguments) = command.split_first().ok_or(ErrorKind::InvalidInput)?;
    let mut engine = UnixStream::connect(socket)?;
    let (mut hello, mut most) = ([0], [0; 8]);
    engine.read_exact(&mut hello)?;
    engine.read_exact(&mut most)?;
    // After the hello, the engine is there for sure, so its number is nobody else's.
    if hello != [HELLO] || !is_closed_off() {
        return Err(io::Error::other("this isn't a sandbox"));
    }
    // They are for the agent. It would inherit it if they were ignored here.
    for signal in [SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP] {
        signal_hook::flag::register(signal, Arc::new(AtomicBool::new(false)))?;
    }
    let others = Others::before()?;
    let mut agent = Command::new(program).args(arguments).spawn()?;
    let mut end = engine.try_clone()?;
    let at_the_end = others.clone();
    thread::spawn(move || {
        // Whatever comes, it is the end.
        let _ = end.read(&mut [0]);
        at_the_end.end()
    });
    let mut tell = engine.try_clone()?;
    let watched = others.clone();
    thread::spawn(move || {
        // This also tells `Ours` in time who comes from whom, so it goes on without a limit.
        while watched.memory() <= u64::from_le_bytes(most) {
            thread::sleep(COUNTS_EACH);
        }
        let _ = tell.write_all(&[FULL]);
        watched.end()
    });
    let status = agent.wait()?;
    if others.end() {
        // Nobody listens any more if the engine has crashed.
        let _ = engine.write_all(&[ENDED]);
    }
    let signal = status.signal().map(|signal| 128 + signal);
    Ok(status.code().or(signal).unwrap_or(1))
}

/// Whether the system refuses a signal to the parent, which belongs to the same user.
pub(super) fn is_closed_off() -> bool {
    getppid().is_some_and(|parent| test_kill_process(parent) == Err(Errno::PERM))
}

/// All that the agent has started, and how to end them.
#[derive(Clone)]
struct Others(Arc<Mutex<Ours>>);

impl Others {
    /// Before the agent starts, since all that are there now are none of its programs.
    fn before() -> io::Result<Self> {
        let me = getpid();
        let leads = getsid(None).is_ok_and(|session| session == me);
        let ours = Ours::new(me.as_raw_nonzero().get(), leads, system::ids()?);
        Ok(Self(Arc::new(Mutex::new(ours))))
    }

    /// Those that are there now.
    fn now(&self) -> io::Result<Found> {
        let mut ours = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(ours.among(&system::ids()?, system::ask))
    }

    /// Ends them. Whether nobody is left.
    ///
    /// One signal to all in the sandbox would also end this program on macOS, before it can say
    /// so.
    fn end(&self) -> bool {
        let begun = Instant::now();
        while begun.elapsed() < MOST_TIME {
            // First all stop, since who still runs can start others behind our back.
            let was_nobody = self.signal(Signal::STOP);
            if let (Ok(true), Ok(true)) = (was_nobody, self.signal(Signal::KILL)) {
                return true;
            }
            thread::sleep(PAUSE);
        }
        false
    }

    /// Whether there was nobody for sure who could get it.
    fn signal(&self, signal: Signal) -> io::Result<bool> {
        // The sandbox can't change any more, but this costs nothing.
        if !is_closed_off() {
            return Err(io::Error::other("this isn't a sandbox"));
        }
        let now = self.now()?;
        for id in now.ids() {
            // It may have ended by now.
            let _ = kill_process(id, signal);
        }
        Ok(now.are_all && now.ours.is_empty())
    }

    /// What they take together, in bytes.
    fn memory(&self) -> u64 {
        let now = self.now().unwrap_or_default();
        now.ids().filter_map(system::memory_of).sum()
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::io::ErrorKind;

    use super::ours::Answer;
    use crate::family::look_at;
    pub use crate::family::{all as ids, memory_of};

    pub fn ask(id: i32) -> Answer {
        match look_at(id) {
            Ok(Some(one)) => Answer::One(one),
            Err(error) if error.kind() == ErrorKind::PermissionDenied => Answer::Refused,
            Ok(None) | Err(_) => Answer::Nobody,
        }
    }
}

/// Only macOS has a holder, but its rules are tested everywhere.
#[cfg(not(target_os = "macos"))]
mod system {
    use std::io::{self, ErrorKind};

    use rustix::process::Pid;

    use super::ours::Answer;

    pub fn ids() -> io::Result<Vec<i32>> {
        Err(ErrorKind::Unsupported.into())
    }

    pub fn ask(_: i32) -> Answer {
        Answer::Nobody
    }

    pub fn memory_of(_: Pid) -> Option<u64> {
        None
    }
}

/// Waits for the holder of one agent.
pub(super) struct Hold {
    listener: UnixListener,
    socket: PathBuf,
}

impl Hold {
    /// The agent has to be able to reach this folder, and nobody else.
    pub fn new(folder: &Path) -> io::Result<Self> {
        let socket = folder.join("hold");
        let listener = UnixListener::bind(&socket)?;
        listener.set_nonblocking(true)?;
        Ok(Self { listener, socket })
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Lets it start the agent, which may take this much memory in bytes with all that it
    /// starts. A fast one can take more for a moment. Before that, nothing else runs in the sandbox, so nobody
    /// else can have come.
    pub fn begin(self, most: Option<u64>, deadline: Instant) -> io::Result<Held> {
        let mut holder = loop {
            match self.listener.accept() {
                Ok((holder, _)) => break holder,
                Err(error) if error.kind() != ErrorKind::WouldBlock => return Err(error),
                Err(_) if Instant::now() >= deadline => return Err(ErrorKind::TimedOut.into()),
                Err(_) => thread::sleep(PAUSE),
            }
        };
        std::fs::remove_file(&self.socket)?;
        holder.set_nonblocking(false)?;
        holder.write_all(&[HELLO])?;
        holder.write_all(&most.unwrap_or(u64::MAX).to_le_bytes())?;
        Ok(Held(holder))
    }
}

/// All in the sandbox ends when this is dropped.
pub(super) struct Held(UnixStream);

/// How it ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Ending {
    /// Whether nobody is left for sure. An agent can end its holder, and then nobody knows.
    pub nobody_is_left: bool,
    /// Whether they had to end because they took too much memory.
    pub memory_full: bool,
}

impl Held {
    /// Ends all, if they haven't ended yet.
    pub fn end(mut self) -> Ending {
        let _ = self.0.shutdown(std::net::Shutdown::Write);
        let _ = self.0.set_read_timeout(Some(MOST_TIME * 2));
        let mut ending = Ending::default();
        let mut said = [0];
        while self.0.read_exact(&mut said).is_ok() {
            ending.memory_full |= said == [FULL];
            ending.nobody_is_left |= said == [ENDED];
        }
        ending
    }
}
