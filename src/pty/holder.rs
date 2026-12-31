//! Ends all that an agent has started, where the system has nothing for that, as macOS.
//!
//! This program starts first in the sandbox, and the agent is its child. Its signals
//! reach only those in the same sandbox, also one that has left its parents and its
//! terminal. **Outside of a sandbox, it would end all programs of the user.** So the
//! holder first makes sure that it can't even reach the engine, which has started it.
//!
//! The engine holds the other end of a socket. When that closes, also because the engine
//! has crashed, everything ends.

use std::ffi::OsString;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{Pid, Signal, getpgid, getpid, getppid, kill_process, test_kill_process};
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};

/// What the engine says first, and what the holder says when nobody is left.
const HELLO: u8 = b'h';
const ENDED: u8 = b'e';
/// New programs can start while the others end.
const MOST_TIME: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(10);
/// macOS gives no program a higher number.
const LAST_ID: i32 = 99_999;

/// Runs the command until it ends or the engine is gone, ends all others in the sandbox, and
/// gives the code with which this program should end.
pub(super) fn hold(socket: &Path, command: &[OsString]) -> io::Result<i32> {
    let (program, arguments) = command.split_first().ok_or(ErrorKind::InvalidInput)?;
    let mut engine = UnixStream::connect(socket)?;
    let mut hello = [0];
    engine.read_exact(&mut hello)?;
    // After the hello, the engine is there for sure, so its number is nobody else's.
    if hello != [HELLO] || !is_closed_off() {
        return Err(io::Error::other("this isn't a sandbox"));
    }
    // They are for the agent. It would inherit it if they were ignored here.
    for signal in [SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP] {
        signal_hook::flag::register(signal, Arc::new(AtomicBool::new(false)))?;
    }
    let mut agent = Command::new(program).args(arguments).spawn()?;
    let mut end = engine.try_clone()?;
    thread::spawn(move || {
        // Whatever comes, it is the end.
        let _ = end.read(&mut [0]);
        end_all()
    });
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

/// To how many the signal went. The system refuses it for all outside of the sandbox.
fn signal_all(signal: Signal) -> usize {
    let me = getpid();
    let others = (2..=LAST_ID).filter_map(Pid::from_raw);
    let others = others.filter(|other| *other != me);
    // One that has ended, but whose parent hasn't asked for its result, takes every signal.
    // It has no group any more.
    let took = |other: &Pid| {
        kill_process(*other, signal).is_ok() && getpgid(Some(*other)) != Err(Errno::SRCH)
    };
    others.filter(took).count()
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

    /// Lets it start the agent. Before that, nothing else runs in the sandbox, so nobody
    /// else can have come.
    pub fn begin(self, deadline: Instant) -> io::Result<Held> {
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
        Ok(Held(holder))
    }
}

/// All in the sandbox ends when this is dropped.
pub(super) struct Held(UnixStream);

impl Held {
    /// Ends all, and says whether nobody is left for sure. An agent can end its holder, and
    /// then nobody knows.
    pub fn end(mut self) -> bool {
        let _ = self.0.shutdown(std::net::Shutdown::Write);
        let _ = self.0.set_read_timeout(Some(MOST_TIME * 2));
        let mut said = [0];
        self.0.read_exact(&mut said).is_ok() && said == [ENDED]
    }
}
