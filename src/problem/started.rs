//! The programs that run for the report.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::process::{Child, Command};

/// Each one leads a group, so that it can be ended with its children. But then Ctrl-C
/// in the terminal doesn't reach them, so whoever ends the report has to end them too.
#[derive(Clone, Debug, Default)]
pub struct Started(Arc<Mutex<Groups>>);

#[derive(Debug, Default)]
struct Groups {
    /// Only those that nobody has waited for, so their numbers are still their own.
    running: Vec<Pid>,
    is_over: bool,
}

impl Started {
    /// Ends all of them. No other one can start any more.
    pub fn end_all(&self) {
        let mut groups = self.groups();
        groups.is_over = true;
        for group in groups.running.drain(..) {
            end(group);
        }
    }

    pub(super) fn start(&self, command: &mut Command) -> io::Result<(Child, Pid)> {
        let mut groups = self.groups();
        if groups.is_over {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let child = command.process_group(0).spawn()?;
        let id = child.id().and_then(|id| i32::try_from(id).ok());
        let id = id.and_then(Pid::from_raw);
        let id = id.ok_or_else(|| io::Error::other("the program has no id"))?;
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
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn end(group: Pid) {
    // If it is gone already, that is fine.
    let _ = kill_process_group(group, Signal::KILL);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn once_it_is_over_nothing_starts() {
        let started = Started::default();
        started.end_all();

        let error = started.start(&mut Command::new("/bin/true")).err();

        let kind = error.expect("should be refused").kind();
        assert_eq!(kind, io::ErrorKind::Interrupted);
    }
}
