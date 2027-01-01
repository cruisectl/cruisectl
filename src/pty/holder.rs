//! Ends all that an agent has started, also if it takes too much memory, where the system has
//! nothing for that, as macOS.
//!
//! This program starts first in the sandbox, and the agent is its child. **A mistake here
//! could end other programs of the user.** Two things keep it from that: [`Ours`] only
//! picks programs of the agent, in all cases but one without the help of the sandbox, and the
//! sandbox refuses signals to all outside. The holder makes sure of the second one by trying it
//! with the engine, which has started it.
//!
//! Its input is a socket, and the engine has the other end. When that closes, also because
//! the engine has crashed, everything ends.

pub(super) mod ours;

use std::ffi::OsString;
use std::io::{self, ErrorKind, Read, Write, pipe, stderr, stdin};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::net::RecvFlags;
use rustix::process::{
    Pid, Signal, getpid, getppid, getsid, kill_process, setsid, test_kill_process,
};
use signal_hook::consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};

use self::ours::{Answer, Found, Ours};
use super::hand_over::{receive, send};
use super::noted::{Note, State, ToNote};
use super::own_git::OwnGit;

/// What the engine says first.
const HELLO: u8 = b'h';
/// What the holder says before it starts the agent.
const READY: u8 = b'r';
/// What the engine answers. Without that, no agent starts, so an engine that has given up can
/// end the holder and nobody is left.
const GO: u8 = b'g';
/// What it says when nobody is left.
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
pub fn hold(command: &[OsString]) -> io::Result<i32> {
    let (program, arguments) = command.split_first().ok_or(ErrorKind::InvalidInput)?;
    let mut engine = UnixStream::from(stdin().as_fd().try_clone_to_owned()?);
    let hello = receive(&engine, RecvFlags::empty())?;
    let Some((HELLO, files)) = hello.filter(|_| cfg!(target_os = "macos") && is_in_sandbox())
    else {
        return Err(io::Error::other("this isn't a sandbox of the engine"));
    };
    let mut files = files.into_iter();
    let note = State::from(files.next().ok_or(ErrorKind::InvalidInput)?);
    let mut most = [0; 8];
    engine.read_exact(&mut most)?;
    // Without a terminal, `/dev/tty` would still be the one of whoever started the engine.
    // With one of its own, this program leads a session already.
    let _ = setsid();
    // They are for the agent. It would inherit it if they were ignored here.
    for signal in [SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP] {
        signal_hook::flag::register(signal, Arc::new(AtomicBool::new(false)))?;
    }
    let input = match files.next() {
        Some(file) => file,
        // The rest is the terminal.
        None => stderr().as_fd().try_clone_to_owned()?,
    };
    let others = Others::before()?;
    engine.write_all(&[READY])?;
    let mut answer = [0];
    engine.read_exact(&mut answer)?;
    if answer != [GO] {
        return Err(io::Error::other(
            "the engine doesn't want the agent any more",
        ));
    }
    note.is_started()?;
    let agent = Command::new(program)
        .args(arguments)
        .stdin(Stdio::from(input))
        .spawn();
    let mut agent = agent.inspect_err(|_| {
        let _ = note.has_ended();
    })?;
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
        // One of the two is enough: a full disk refuses the first, and nobody listens to the
        // second if the engine has crashed.
        let _ = note.has_ended();
        let _ = engine.write_all(&[ENDED]);
    }
    let signal = status.signal().map(|signal| 128 + signal);
    Ok(status.code().or(signal).unwrap_or(1))
}

/// Whether the sandbox keeps the engine away from this program, which belongs to the same user.
pub(super) fn is_in_sandbox() -> bool {
    let engine = getppid();
    // Without the engine, the first program is the parent, and that one never gets a signal.
    engine.is_some_and(|engine| engine != Pid::INIT) && is_closed_off() && getppid() == engine
}

/// Whether the system refuses both to ask about the parent and to send it a signal. Once the
/// engine is gone, that says nothing any more.
fn is_closed_off() -> bool {
    getppid().is_some_and(|parent| {
        let answer = system::ask(parent.as_raw_nonzero().get());
        matches!(answer, Answer::Refused) && test_kill_process(parent) == Err(Errno::PERM)
    })
}

/// All that the agent has started, and how to end them.
#[derive(Clone)]
struct Others(Arc<Mutex<Ours>>);

impl Others {
    /// Before the agent starts, since all that are there now are none of its programs.
    fn before() -> io::Result<Self> {
        let me = getpid();
        if getsid(None)? != me {
            // Then the session of the agent would be that of strangers too.
            return Err(io::Error::other("this program leads no session"));
        }
        let ours = Ours::new(me.as_raw_nonzero().get(), system::ids()?);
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
        // `Ours` relies on the sandbox where nothing else speaks for a program.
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

/// Only macOS has a holder, but all of it is built everywhere.
#[cfg(not(target_os = "macos"))]
mod system {
    use std::io::{self, ErrorKind};

    use super::Pid;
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

/// The engine's side of the holder of one agent, before that starts.
pub(super) struct Hold {
    ours: UnixStream,
    theirs: Option<OwnedFd>,
    /// What the agent reads, unless it has a terminal.
    input: Option<OwnedFd>,
    writer: Option<OwnedFd>,
    most: Option<u64>,
    is_full: Arc<AtomicBool>,
    note: ToNote,
    git: Option<OwnGit>,
}

impl Hold {
    /// The agent may take this much memory in bytes with all that it starts. A fast one can
    /// take more for a moment.
    pub fn new(has_terminal: bool, most: Option<u64>, note: ToNote) -> io::Result<Self> {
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
            note,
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
    pub fn begin(self, holder: Pid, deadline: Instant) -> io::Result<Held> {
        let mut engine = self.ours;
        let note = self.note.write(holder)?;
        let mut files = vec![note.as_fd()];
        files.extend(self.input.iter().map(AsFd::as_fd));
        send(&engine, HELLO, &files)?;
        engine.write_all(&self.most.unwrap_or(u64::MAX).to_le_bytes())?;
        let left = deadline.saturating_duration_since(Instant::now());
        engine.set_read_timeout(Some(left.max(PAUSE)))?;
        let mut said = [0];
        let is_ready = engine.read_exact(&mut said).is_ok() && said == [READY];
        if !is_ready {
            return Err(io::Error::other("the sandbox of macOS couldn't be set up"));
        }
        engine.set_nonblocking(true)?;
        // The last thing that can fail, since the agent starts with it.
        engine.write_all(&[GO])?;
        Ok(Held {
            engine,
            nobody_is_left: false,
            is_gone: false,
            is_full: self.is_full,
            note: Some(note),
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
    note: Option<Note>,
    _git: Option<OwnGit>,
}

impl Held {
    /// With this instead of a holder.
    #[cfg(test)]
    pub fn played(engine: UnixStream) -> Self {
        Self {
            engine,
            nobody_is_left: false,
            is_gone: false,
            is_full: Arc::default(),
            note: None,
            _git: None,
        }
    }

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
                    if said == [ENDED] {
                        self.nobody_is_left = true;
                        self.note.take().into_iter().for_each(Note::delete);
                    }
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
