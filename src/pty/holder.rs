//! Ends all that an agent has started, also if it takes too much memory, where the system has
//! nothing for that, as macOS.
//!
//! This program starts first in the sandbox, and the agent is its child. Its signals
//! reach only those in the same sandbox, also one that has left its parents and its
//! terminal. **Outside of a sandbox, it would end all programs of the user.** So the
//! holder first makes sure that it can't even reach the engine, which has started it.
//!
//! Its input is a socket, and the engine has the other end. When that closes, also because
//! the engine has crashed, everything ends.

use std::ffi::OsString;
use std::io::{self, ErrorKind, Read, Write, pipe, stderr, stdin};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::net::RecvFlags;
use rustix::process::{
    Pid, Signal, getpgid, getpid, getppid, kill_process, setsid, test_kill_process,
};
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};

use super::hand_over::{receive, send};
use super::own_git::OwnGit;
#[cfg(target_os = "macos")]
use crate::family::memory_of;

/// What the engine says first.
const HELLO: u8 = b'h';
/// What the holder says before it starts the agent.
const READY: u8 = b'r';
/// What it says when nobody is left.
const ENDED: u8 = b'e';
/// What it says when it ends them because of their memory.
const FULL: u8 = b'm';
/// New programs can start while the others end.
const MOST_TIME: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(10);
/// How often the memory is counted. That takes some 10 ms.
const COUNTS_EACH: Duration = Duration::from_secs(1);
/// macOS gives no program a higher number.
const LAST_ID: i32 = 99_999;

/// Runs the command until it ends or the engine is gone, ends all others in the sandbox, and
/// gives the code with which this program should end.
pub fn hold(command: &[OsString]) -> io::Result<i32> {
    let (program, arguments) = command.split_first().ok_or(ErrorKind::InvalidInput)?;
    let mut engine = UnixStream::from(stdin().as_fd().try_clone_to_owned()?);
    let hello = receive(&engine, RecvFlags::empty())?;
    // After the hello, the engine is there for sure, so its number is nobody else's.
    let Some((HELLO, files)) = hello.filter(|_| cfg!(target_os = "macos") && is_closed_off())
    else {
        return Err(io::Error::other("this isn't a sandbox of the engine"));
    };
    let mut most = [0; 8];
    engine.read_exact(&mut most)?;
    // Without a terminal, `/dev/tty` would still be the one of whoever started the engine.
    // With one of its own, this program leads a session already.
    let _ = setsid();
    // They are for the agent. It would inherit it if they were ignored here.
    for signal in [SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP] {
        signal_hook::flag::register(signal, Arc::new(AtomicBool::new(false)))?;
    }
    let input = match files.into_iter().next() {
        Some(file) => file,
        // The rest is the terminal.
        None => stderr().as_fd().try_clone_to_owned()?,
    };
    engine.write_all(&[READY])?;
    let mut agent = Command::new(program)
        .args(arguments)
        .stdin(Stdio::from(input))
        .spawn()?;
    let mut end = engine.try_clone()?;
    thread::spawn(move || {
        // Whatever comes, it is the end.
        let _ = end.read(&mut [0]);
        end_all()
    });
    let most = u64::from_le_bytes(most);
    if most < u64::MAX {
        let mut tell = engine.try_clone()?;
        thread::spawn(move || {
            while memory() <= most {
                thread::sleep(COUNTS_EACH);
            }
            let _ = tell.write_all(&[FULL]);
            end_all()
        });
    }
    let status = agent.wait()?;
    if end_all() {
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

/// Ends everybody but this program. Whether nobody is left.
///
/// One signal to all of them would also end this program on macOS, before it can say so.
fn end_all() -> bool {
    let begun = Instant::now();
    while begun.elapsed() < MOST_TIME {
        // First all stop, since who still runs can start others behind our back.
        if signal_all(Signal::STOP) + signal_all(Signal::KILL) == 0 {
            return true;
        }
        thread::sleep(PAUSE);
    }
    false
}

/// To how many the signal went.
fn signal_all(signal: Signal) -> usize {
    others(|other| kill_process(other, signal)).count()
}

/// What all others take together, in bytes.
fn memory() -> u64 {
    others(test_kill_process).filter_map(memory_of).sum()
}

/// Only macOS has a holder, but all of it is built everywhere.
#[cfg(not(target_os = "macos"))]
fn memory_of(_: Pid) -> Option<u64> {
    None
}

/// All in the sandbox for whom this works. The system refuses signals to those outside.
fn others(signal: impl Fn(Pid) -> rustix::io::Result<()>) -> impl Iterator<Item = Pid> {
    let me = getpid();
    let others = (2..=LAST_ID).filter_map(Pid::from_raw);
    let others = others.filter(move |other| *other != me);
    // One that has ended, but whose parent hasn't asked for its result, takes every signal.
    // It has no group any more.
    let took =
        move |other: &Pid| signal(*other).is_ok() && getpgid(Some(*other)) != Err(Errno::SRCH);
    others.filter(took)
}

/// The engine's side of the holder of one agent, before that starts.
pub(super) struct Hold {
    ours: UnixStream,
    theirs: Option<OwnedFd>,
    /// What the agent reads, unless it has a terminal.
    input: Option<OwnedFd>,
    writer: Option<OwnedFd>,
    most: Option<u64>,
    is_full: Arc<AtomicBool>,
    git: Option<OwnGit>,
}

impl Hold {
    /// The agent may take this much memory in bytes with all that it starts. A fast one can
    /// take more for a moment.
    pub fn new(has_terminal: bool, most: Option<u64>) -> io::Result<Self> {
        let (ours, theirs) = UnixStream::pair()?;
        let pipe = if has_terminal { None } else { Some(pipe()?) };
        let (input, writer) = pipe.unzip();
        Ok(Self {
            ours,
            theirs: Some(theirs.into()),
            input: input.map(OwnedFd::from),
            writer: writer.map(OwnedFd::from),
            most,
            is_full: Arc::default(),
            git: None,
        })
    }

    /// Leaves this there until all have ended.
    pub fn keep(&mut self, git: OwnGit) {
        self.git = Some(git);
    }

    /// The input of the holder. It is there only once.
    pub fn socket(&mut self) -> io::Result<OwnedFd> {
        self.theirs.take().ok_or_else(|| ErrorKind::NotFound.into())
    }

    /// Where the input of the agent is written to, unless it has a terminal.
    pub fn writer(&mut self) -> Option<OwnedFd> {
        self.writer.take()
    }

    /// How much memory it may take, and whether it had to end because of that. This is known
    /// once it has ended.
    pub fn watched(&self) -> Option<(u64, Arc<AtomicBool>)> {
        Some((self.most?, Arc::clone(&self.is_full)))
    }

    /// Lets the holder start the agent, once it is in the sandbox.
    pub fn begin(self, deadline: Instant) -> io::Result<Held> {
        let mut engine = self.ours;
        let input: Vec<_> = self.input.iter().map(AsFd::as_fd).collect();
        send(&engine, HELLO, &input)?;
        engine.write_all(&self.most.unwrap_or(u64::MAX).to_le_bytes())?;
        let left = deadline.saturating_duration_since(Instant::now());
        engine.set_read_timeout(Some(left.max(PAUSE)))?;
        let mut said = [0];
        let is_ready = engine.read_exact(&mut said).is_ok() && said == [READY];
        if !is_ready {
            return Err(io::Error::other("the sandbox of macOS couldn't be set up"));
        }
        engine.set_nonblocking(true)?;
        Ok(Held {
            engine,
            nobody_is_left: false,
            is_gone: false,
            is_full: self.is_full,
            _git: self.git,
        })
    }
}

/// The engine's side of the holder while the agent runs. All in the sandbox ends when this is
/// dropped.
pub(super) struct Held {
    engine: UnixStream,
    nobody_is_left: bool,
    is_gone: bool,
    is_full: Arc<AtomicBool>,
    _git: Option<OwnGit>,
}

impl Held {
    /// Ends all, if they haven't ended yet. This doesn't wait.
    pub fn end(&self) {
        let _ = self.engine.shutdown(std::net::Shutdown::Write);
    }

    /// Reads what the holder has said since.
    pub fn look(&mut self) {
        let mut said = [0];
        loop {
            match self.engine.read(&mut said) {
                Ok(0) => self.is_gone = true,
                Ok(_) => {
                    self.nobody_is_left |= said == [ENDED];
                    if said == [FULL] {
                        self.is_full.store(true, Ordering::Release);
                    }
                    continue;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => self.is_gone |= error.kind() != ErrorKind::WouldBlock,
            }
            return;
        }
    }

    /// Whether nobody but the holder is left for sure.
    pub fn nobody_is_left(&self) -> bool {
        self.nobody_is_left
    }

    /// Whether the holder has ended. An agent can end it, and then nobody knows who is left.
    pub fn is_gone(&self) -> bool {
        self.is_gone
    }
}
