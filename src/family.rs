//! Finds the processes that a program started, also those that left its group.
//! That takes a moment, so the search may not be called where others wait.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

use std::collections::HashSet;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::Path;

use rustix::process::{Pid, Signal, getpgrp, getpid, kill_process, kill_process_group};
#[cfg(target_os = "linux")]
use rustix::process::{PidfdFlags, pidfd_open, pidfd_send_signal};
use tokio::task::spawn_blocking;

use crate::clean::clean;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
#[cfg(target_os = "macos")]
pub use macos::{all, look_at, memory_of, programs_in};

/// In characters. The system allows 15 bytes for programs.
const LONGEST_NAME: usize = 32;

/// One process. The time of its start tells it from a later one with its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Process {
    pub id: i32,
    pub parent: i32,
    pub session: i32,
    pub start: u64,
}

#[derive(Clone)]
pub(crate) struct Family {
    /// `None` if it has ended before anybody could look.
    leader: Option<Process>,
    /// The number of a session whose members all count.
    session: Option<i32>,
    mark: Vec<u8>,
    known: HashSet<Process>,
}

impl Family {
    /// `mark` is a variable that children inherit from the program, as
    /// `NAME=value`. Nothing else may have it, so the value has to be random.
    pub fn new(leader: Pid, mark: OsString) -> Self {
        Self {
            leader: Process::of(leader),
            session: None,
            mark: mark.into_vec(),
            known: HashSet::new(),
        }
    }

    /// The same with all in the session of this program. Nobody may look any more once
    /// somebody has waited for it, since others can have the number then.
    pub fn with_session(leader: Pid, mark: OsString) -> Self {
        Self {
            session: Some(leader.as_raw_nonzero().get()),
            ..Self::new(leader, mark)
        }
    }

    /// Looks where nobody waits for this thread.
    pub async fn look_aside(&mut self) {
        let mut family = self.clone();
        let looking = spawn_blocking(move || {
            family.look();
            family
        });
        match looking.await {
            Ok(family) => *self = family,
            Err(_) => tracing::warn!("could not look for the processes of a program"),
        }
    }

    /// Remembers who belongs to the program now.
    pub fn look(&mut self) {
        let all = processes();
        let known = self.known.iter().chain(&self.leader);
        let known = known.filter(|process| process.is_there());
        let mut ids: HashSet<i32> = known.map(|process| process.id).collect();
        let is_marked = |one: &&Process| {
            self.session.is_some_and(|session| one.session == session) || self.has_mark(one.id)
        };
        ids.extend(all.iter().filter(is_marked).map(|one| one.id));
        // Each round finds one more generation.
        loop {
            let before = ids.len();
            let children = all.iter().filter(|one| ids.contains(&one.parent));
            let children: Vec<_> = children.map(|one| one.id).collect();
            ids.extend(children);
            if ids.len() == before {
                break;
            }
        }
        let ours = all.into_iter().filter(|one| ids.contains(&one.id));
        self.known = ours.collect();
    }

    fn has_mark(&self, id: i32) -> bool {
        system::has_variable(id, &self.mark)
    }

    /// Ends all that are known.
    pub fn kill(&self) {
        for process in &self.known {
            process.send(Signal::KILL);
        }
    }

    /// Those that have not ended yet.
    pub fn left(&self) -> Vec<Process> {
        let left = self.known.iter().filter(|process| process.is_there());
        left.copied().collect()
    }

    pub fn is_gone(&self) -> bool {
        !self.known.iter().any(Process::is_there)
    }

    /// Whether the last search was empty. That says more than `is_gone`: those it
    /// found may have started others before they ended.
    pub fn found_nobody(&self) -> bool {
        self.known.is_empty()
    }
}

impl Process {
    /// `None` if it has ended.
    pub fn of(id: Pid) -> Option<Self> {
        system::read(id.as_raw_nonzero().get())
    }

    /// `None` for what may never be ended: the first process, this one, and
    /// numbers that stand for more than one process.
    fn target(&self) -> Option<Pid> {
        let is_allowed = self.id > 1 && self.id != getpid().as_raw_nonzero().get();
        is_allowed.then(|| Pid::from_raw(self.id)).flatten()
    }

    /// Does nothing if it has ended.
    pub fn send(&self, signal: Signal) {
        if let Some(id) = self.target() {
            self.send_to(id, signal);
        }
    }

    /// The handle stays with the process, so between the look at its start and
    /// the signal nobody else can get the number.
    #[cfg(target_os = "linux")]
    fn send_to(&self, id: Pid, signal: Signal) {
        match pidfd_open(id, PidfdFlags::empty()) {
            Ok(handle) if self.is_there() => {
                let _ = pidfd_send_signal(handle, signal);
            }
            // A kernel without these handles.
            Err(rustix::io::Errno::NOSYS) => self.send_by_number(id, signal),
            _ => {}
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn send_to(&self, id: Pid, signal: Signal) {
        self.send_by_number(id, signal);
    }

    fn send_by_number(&self, id: Pid, signal: Signal) {
        if self.is_there() {
            let _ = kill_process(id, signal);
        }
    }

    /// Its name, or `None` if it has ended.
    pub fn name(&self) -> Option<String> {
        let name = system::name(self.id)?;
        self.is_there().then(|| plain_name(&name))
    }

    /// Whether it goes on without this terminal on purpose, as `nohup` makes
    /// programs do: it ignores that a terminal is closed, and has it not open.
    pub fn is_detached(&self, terminal: &Path) -> bool {
        system::is_detached(self.id, terminal)
    }

    pub fn is_there(&self) -> bool {
        self.now().is_some()
    }

    /// How it is now, or `None` if it has ended.
    pub fn now(&self) -> Option<Self> {
        system::read(self.id).filter(|now| now.start == self.start)
    }
}

/// All that are in the session of this program, itself included. It has to be
/// one that nobody has waited for yet: later, others can have its number.
pub(crate) fn members(leader: Pid) -> Vec<Process> {
    let id = leader.as_raw_nonzero().get();
    let mut all = processes();
    all.retain(|one| one.session == id);
    all
}

/// Whether this can be the group of a program that we started. 1 would mean
/// every process of this user.
fn is_other_group(id: Pid) -> bool {
    id != Pid::INIT && id != getpgrp()
}

/// Only for a leader that nobody has waited for yet, so that the number is
/// still its own.
pub(crate) fn signal_group(leader: Pid, signal: Signal) {
    if is_other_group(leader) {
        let _ = kill_process_group(leader, signal);
    }
}

/// Programs choose their names, so one could hold signs that change the screen.
fn plain_name(name: &[u8]) -> String {
    let name = clean(String::from_utf8_lossy(name).trim_end());
    let name = name.chars().filter(|c| !c.is_control());
    name.take(LONGEST_NAME).collect()
}

/// All that run now, also those of others.
pub(crate) fn processes() -> Vec<Process> {
    system::ids().into_iter().filter_map(system::read).collect()
}

/// Programs, and a computer on which searches are slow.
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod fake {
    use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write, pipe};
    use std::process::Command;
    use std::sync::mpsc::{Sender, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use tokio::runtime::{Builder, Runtime};
    use tokio::task::spawn_blocking;

    use super::{Pid, Process, Signal};

    /// What a test started. It ends with the test, also if that fails.
    pub struct Started(pub Vec<Process>);

    impl Started {
        pub fn is_gone(&self) -> bool {
            !self.0.iter().any(Process::is_there)
        }
    }

    impl Drop for Started {
        fn drop(&mut self) {
            for one in &self.0 {
                one.send(Signal::KILL);
            }
        }
    }

    pub fn process(id: &str) -> Process {
        let id = Pid::from_raw(id.trim().parse().expect("a number"));
        Process::of(id.expect("an id")).expect("it runs")
    }

    /// The words for a shell that start what follows them in a session of its own.
    #[cfg(target_os = "linux")]
    pub const SETSID: &str = "setsid";
    /// The same where there is no such program.
    #[cfg(not(target_os = "linux"))]
    pub const SETSID: &str = "/usr/bin/perl -MPOSIX -e 'setsid; exec @ARGV'";

    /// Runs this script of a shell in a session of its own.
    pub fn in_own_session(script: &str) -> Command {
        let mut command = Command::new("sh");
        let start = format!("exec {SETSID} sh -c \"$1\"");
        command.args(["-c", &start, "sh", script]);
        command
    }

    /// Does one search after the other, so a test can hold them up.
    pub fn slow_runtime() -> Runtime {
        let mut runtime = Builder::new_current_thread();
        let runtime = runtime.enable_all().max_blocking_threads(1).build();
        runtime.expect("a runtime")
    }

    /// Whatever searches from now on waits until this is dropped.
    pub fn hold_searches() -> Sender<()> {
        let (release, held) = channel();
        spawn_blocking(move || held.recv());
        release
    }

    /// Waits for the searches that were begun. It blocks the runtime on purpose:
    /// until the test waits for something else, nobody hears what they found.
    pub fn finish_searches() {
        let (tell, told) = channel();
        spawn_blocking(move || tell.send(()));
        told.recv().expect("should search");
    }

    /// Waits for a line, starts a program and ends. `3` is its input.
    pub const LINK: &str = "read -r _ <&3; sleep 1000 & echo $!";

    /// The other end of a `LINK`.
    pub struct Link {
        input: PipeWriter,
        output: BufReader<PipeReader>,
    }

    impl Link {
        /// Also what it needs as its input and output.
        pub fn new() -> (Self, PipeReader, PipeWriter) {
            let (theirs, input) = pipe().expect("a pipe");
            let (output, writer) = pipe().expect("a pipe");
            let output = BufReader::new(output);
            (Self { input, output }, theirs, writer)
        }

        pub fn read(&mut self) -> Process {
            let mut line = String::new();
            self.output.read_line(&mut line).expect("read");
            process(&line)
        }

        /// Gives the program that it has started, once it has ended itself.
        pub fn go_on(&mut self, link: &Process) -> Process {
            self.input.write_all(b"\n").expect("write");
            let next = self.read();
            let start = Instant::now();
            while link.is_there() {
                assert!(start.elapsed() < Duration::from_secs(20), "should end");
                thread::sleep(Duration::from_millis(5));
            }
            next
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};

    use super::*;

    fn sleeper() -> (Child, Pid) {
        let child = Command::new("sleep").arg("1000").spawn().expect("start");
        let id = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        (child, id.expect("an id"))
    }

    #[test]
    fn a_later_process_with_the_same_number_is_not_the_leader() {
        let (mut child, id) = sleeper();
        let mut family = Family::new(id, "NOT=there".into());
        family.look();
        let found = family.known.len();

        family.leader = family.leader.map(|leader| Process { start: 1, ..leader });
        family.known.clear();
        family.look();

        child.kill().expect("should kill");
        child.wait().expect("should end");
        assert_eq!((found, family.known.len()), (1, 0));
    }

    #[test]
    fn a_later_process_with_the_same_number_gets_no_signal() {
        let (mut child, id) = sleeper();
        let now = Process::of(id).expect("it runs");

        // 0 as a start is never right, so this can only reach the sleeper.
        Process { start: 0, ..now }.send(Signal::KILL);
        let survived = child.try_wait().expect("should look").is_none();
        now.send(Signal::KILL);

        let status = child.wait().expect("should end");
        assert!(survived);
        assert!(!status.success());
    }

    #[test]
    fn children_and_those_in_a_session_are_found() {
        let script = "sleep 1000 & echo $!; wait";
        let mut command = fake::in_own_session(script);
        let mut child = command.stdout(Stdio::piped()).spawn().expect("start");
        let mut line = String::new();
        let output = child.stdout.take().expect("an output");
        BufReader::new(output).read_line(&mut line).expect("read");
        let sleeper = fake::Started(vec![fake::process(&line)]);
        let id = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
        let id = id.expect("an id");

        let mut family = Family::new(id, "NOT=there".into());
        family.look();
        let found = family.left();
        let session = members(id);
        let name = sleeper.0[0].name();
        family.kill();
        child.wait().expect("should end");

        let number = id.as_raw_nonzero().get();
        assert_eq!(sleeper.0[0].parent, number);
        for all in [found, session] {
            assert_eq!(all.len(), 2, "{all:?}");
            assert!(all.contains(&sleeper.0[0]));
            assert!(all.iter().all(|one| one.session == number));
        }
        assert_eq!(name.as_deref(), Some("sleep"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_look_from_a_sandbox_tells_the_same() {
        let (mut child, id) = sleeper();
        let number = id.as_raw_nonzero().get();
        let there = all().expect("should be told");
        let (seen, read) = (look_at(number), Process::of(id));
        let of_others = look_at(1);
        child.kill().expect("should kill");
        child.wait().expect("should end");

        assert!(there.contains(&number));
        assert_eq!(seen.expect("should be told"), read);
        let refused = of_others.expect_err("belongs to somebody else");
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(look_at(number).expect("should be told"), None);
    }

    #[test]
    fn a_name_can_not_change_the_screen() {
        let name = plain_name(b"a\x1b[31m\nb\xff\xe2\x80\xaec\n");
        assert!(
            !name.contains(|c: char| c.is_control() || c == '\u{202e}'),
            "{name:?}"
        );
        assert!(name.starts_with('a') && name.contains('b'), "{name:?}");
        assert_eq!(plain_name(&[b'x'; 500]).len(), 32);
        assert_eq!(plain_name(b"sleep\n"), "sleep");
    }

    #[test]
    fn some_numbers_never_get_a_signal() {
        let own = getpid().as_raw_nonzero().get();
        // Nothing is sent, since a missing safeguard would end more than this test.
        let target = |id| {
            let one = Process {
                id,
                parent: 1,
                session: 1,
                start: 0,
            };
            one.target().map(|id| id.as_raw_nonzero().get())
        };
        assert_eq!([-1, 0, 1, own].map(target), [None; 4]);
        assert_eq!(target(own + 1), Some(own + 1));
    }

    #[test]
    fn our_own_group_and_the_first_never_get_a_signal() {
        let other = Pid::from_raw(getpgrp().as_raw_nonzero().get() + 1);
        assert!(!is_other_group(Pid::INIT));
        assert!(!is_other_group(getpgrp()));
        assert!(is_other_group(other.expect("not zero")));
    }
}
