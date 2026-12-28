//! The programs that run for the report.

use std::io;
use std::mem;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::process::{Child, Command};

/// How long a program that is just starting may hold up the end. It is hardly ever more
/// than a moment, but its file can be on a disk that is gone.
const STARTING: Duration = Duration::from_secs(1);

/// Each one leads a group, so that it can be ended with its children. But then Ctrl-C
/// in the terminal doesn't reach them, so whoever ends the report has to end them too.
#[derive(Clone, Debug, Default)]
pub struct Started(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    groups: Mutex<Groups>,
    /// One that was starting has started, or couldn't.
    has_started: Condvar,
}

#[derive(Debug, Default)]
struct Groups {
    /// Only those that nobody has waited for, so their numbers are still their own.
    running: Vec<Pid>,
    /// Those whose numbers nobody knows yet.
    starting: usize,
    is_over: bool,
}

impl Started {
    /// Ends all of them. No other one can start any more. Whoever calls this may end this
    /// program next, and then nobody would be left to end one that is just starting.
    /// `false` if somebody else has done it before.
    pub fn end_all(&self) -> bool {
        self.end_all_within(STARTING)
    }

    fn end_all_within(&self, limit: Duration) -> bool {
        let mut groups = self.groups();
        let is_first = !mem::replace(&mut groups.is_over, true);
        for group in groups.running.drain(..) {
            end(group);
        }
        let is_starting = |groups: &mut Groups| groups.starting > 0;
        let waited = self
            .0
            .has_started
            .wait_timeout_while(groups, limit, is_starting);
        drop(waited);
        is_first
    }

    pub(super) fn start(&self, command: &mut Command) -> io::Result<(Child, Pid)> {
        command.process_group(0);
        self.start_with(|| command.spawn())
    }

    /// Nobody may have to wait long for `spawn`: it takes until the program has really begun,
    /// and its file can be on a disk that is gone.
    fn start_with(&self, spawn: impl FnOnce() -> io::Result<Child>) -> io::Result<(Child, Pid)> {
        let mut groups = self.groups();
        if groups.is_over {
            return Err(io::ErrorKind::Interrupted.into());
        }
        groups.starting += 1;
        drop(groups);
        let child = spawn();
        let mut groups = self.groups();
        groups.starting -= 1;
        self.0.has_started.notify_all();
        let child = child?;
        let id = child.id().and_then(|id| i32::try_from(id).ok());
        let id = id.and_then(Pid::from_raw);
        let id = id.ok_or_else(|| io::Error::other("the program has no id"))?;
        // Whoever waits for this one goes on only once the lock is free, so after its end.
        if groups.is_over {
            end(id);
            return Err(io::ErrorKind::Interrupted.into());
        }
        groups.running.push(id);
        Ok((child, id))
    }

    /// Ends what is left of this one. Call it before you wait for the program.
    pub(super) fn end(&self, group: Pid) {
        let mut groups = self.groups();
        if let Some(at) = groups.running.iter().position(|other| *other == group) {
            end(groups.running.swap_remove(at));
        }
    }

    fn groups(&self) -> MutexGuard<'_, Groups> {
        self.0.groups.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn end(group: Pid) {
    // If it is gone already, that is fine.
    let _ = kill_process_group(group, Signal::KILL);
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use tokio::io::AsyncReadExt;
    use tokio::time::timeout;

    use super::*;

    const LONG: Duration = Duration::from_secs(10);

    /// As if its file were on a disk that is gone.
    #[tokio::test]
    async fn a_program_that_hangs_while_it_starts_holds_up_nobody() {
        let started = Started::default();
        let (starts, starting) = mpsc::channel();
        let (ends, ended) = mpsc::channel();
        let other = started.clone();
        thread::spawn(move || {
            starting.recv().expect("it should start");
            other.end_all();
            let _ = ends.send(());
        });
        let mut output = None;

        let result = started.start_with(|| {
            starts.send(()).expect("somebody waits");
            ended.recv_timeout(LONG).expect("nobody should wait for it");
            let mut command = Command::new("/bin/sleep");
            let mut child = command
                .arg("1000")
                .process_group(0)
                .stdout(Stdio::piped())
                .spawn()?;
            output = child.stdout.take();
            Ok(child)
        });

        let error = result.expect_err("should be refused");
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        let mut output = output.expect("it has started");
        let read = timeout(LONG, output.read_to_end(&mut Vec::new())).await;
        read.expect("it should be ended").expect("read");
    }

    #[tokio::test]
    async fn whoever_ends_all_waits_for_one_that_is_just_starting() {
        let started = Started::default();
        let (ends, ended) = mpsc::channel();
        let other = started.clone();

        let result = started.start_with(|| {
            thread::spawn(move || {
                // Longer than this test waits: it has to hear that the program is there.
                other.end_all_within(6 * LONG);
                let _ = ends.send(());
            });
            while !started.groups().is_over {
                thread::yield_now();
            }
            let early = ended.recv_timeout(Duration::from_millis(100));
            early.expect_err("it should wait");
            Command::new("/bin/sleep")
                .arg("1000")
                .process_group(0)
                .spawn()
        });

        let error = result.expect_err("should be refused");
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        ended.recv_timeout(LONG).expect("it should go on");
    }

    #[test]
    fn once_it_is_over_nothing_starts() {
        let started = Started::default();
        started.end_all();

        let error = started
            .start_with(|| panic!("it should not even try"))
            .err();

        let kind = error.expect("should be refused").kind();
        assert_eq!(kind, io::ErrorKind::Interrupted);
    }
}
