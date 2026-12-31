//! Everyone who ends together with a program.
//!
//! What runs in a sandbox can't leave it, so all of it ends. A shell of the user
//! ends like in any terminal: only its session does. What the user detached
//! stays, and that is a session of its own (`setsid`, a server of tmux) or a
//! program that ignores the closed terminal and doesn't use it (`nohup`).

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rustix::process::{Pid, Signal};
use tokio::task::spawn_blocking;

use super::Leftover;
use super::holder::Held;
use crate::family::{Family, Process, members};

/// How long a program may take to end after its terminal was closed.
const PATIENCE: Duration = Duration::from_secs(3);
/// The same for an agent that nobody watches, which may still have to tell what
/// it did.
const LONG_PATIENCE: Duration = Duration::from_secs(10);

/// How to send a signal.
pub(super) type Send = fn(&Process, Signal);

#[derive(Clone)]
pub(super) enum Crew {
    Sandbox {
        /// `bwrap`, which leads the session.
        leader: Pid,
        family: Family,
        has_terminal: bool,
    },
    /// In a sandbox that ends through a program of ours in it.
    Held {
        /// That program, which leads the session.
        leader: Pid,
        held: Arc<Mutex<Held>>,
        has_terminal: bool,
        /// Those in the session. Others can have left it.
        known: Vec<Process>,
    },
    Terminal {
        leader: Pid,
        /// The path of the terminal.
        terminal: PathBuf,
        known: Vec<Process>,
        send: Send,
    },
}

impl Crew {
    /// `mark` is a variable that everything in the sandbox has, and nothing else.
    pub fn in_sandbox(leader: Pid, mark: OsString) -> Self {
        let family = Family::new(leader, mark);
        Self::Sandbox {
            leader,
            family,
            has_terminal: true,
        }
    }

    /// The same for one with pipes that may have to be asked to end.
    pub fn with_pipes(leader: Pid, mark: OsString) -> Self {
        Self::Sandbox {
            leader,
            family: Family::new(leader, mark),
            has_terminal: false,
        }
    }

    pub fn held(leader: Pid, held: Held, has_terminal: bool) -> Self {
        Self::Held {
            leader,
            held: Arc::new(Mutex::new(held)),
            has_terminal,
            known: Vec::new(),
        }
    }

    pub fn in_terminal(leader: Pid, terminal: PathBuf, send: Send) -> Self {
        Self::Terminal {
            leader,
            terminal,
            known: Vec::new(),
            send,
        }
    }

    pub fn is_sandbox(&self) -> bool {
        matches!(self, Self::Sandbox { .. } | Self::Held { .. })
    }

    /// Whether the program that we started ends the others. So it has to be the last one.
    pub fn is_held(&self) -> bool {
        matches!(self, Self::Held { .. })
    }

    /// Finds out who is there now. Nobody may have waited for the leader yet,
    /// so that its number, and with it that of the session, is still its own.
    pub async fn look(&mut self) {
        match self {
            Self::Sandbox { family, .. } => family.look_aside().await,
            Self::Held {
                leader,
                held,
                known,
                ..
            } => {
                let leader = *leader;
                if let Ok(found) = spawn_blocking(move || members(leader)).await {
                    *known = found;
                }
                lock(held).look();
            }
            Self::Terminal {
                leader,
                terminal,
                known,
                ..
            } => {
                let (leader, terminal) = (*leader, terminal.clone());
                let looking = spawn_blocking(move || attached(leader, &terminal));
                match looking.await {
                    Ok(found) => *known = found,
                    Err(_) => tracing::warn!("could not look for the programs of a shell"),
                }
            }
        }
    }

    /// The same for a shell whose session is given up, where nothing can wait.
    pub fn look_at_once(&mut self) {
        if let Self::Terminal {
            leader,
            terminal,
            known,
            ..
        } = self
        {
            *known = attached(*leader, terminal);
        }
        if let Self::Held { leader, known, .. } = self {
            *known = members(*leader);
        }
    }

    /// Those that `look` has found and that have neither ended nor detached themselves
    /// since.
    pub fn left(&self) -> Vec<Process> {
        match self {
            Self::Sandbox { family, .. } => family.left(),
            Self::Held { known, .. } => {
                let is_left = |one: &&Process| one.now().is_some();
                known.iter().filter(is_left).copied().collect()
            }
            Self::Terminal {
                leader,
                terminal,
                known,
                ..
            } => {
                let session = leader.as_raw_nonzero().get();
                let is_left = |one: &&Process| {
                    let now = one.now();
                    now.is_some_and(|now| now.session == session) && !one.is_detached(terminal)
                };
                known.iter().filter(is_left).copied().collect()
            }
        }
    }

    /// Whether the last search was empty, see `Family::found_nobody`.
    pub fn found_nobody(&self) -> bool {
        match self {
            Self::Sandbox { family, .. } => family.found_nobody(),
            Self::Held { held, .. } => lock(held).nobody_is_left(),
            Self::Terminal { known, .. } => known.is_empty(),
        }
    }

    pub fn names_of_left(&self) -> Vec<Leftover> {
        let left = self.left().into_iter();
        let mut left: Vec<_> = left
            .map(|one| Leftover {
                id: one.id.unsigned_abs(),
                name: one.name().unwrap_or_default(),
            })
            .collect();
        left.sort_unstable_by_key(|one| one.id);
        left
    }

    /// How long they may take to end after that.
    pub fn patience(&self) -> Duration {
        if self.is_piped() {
            LONG_PATIENCE
        } else {
            PATIENCE
        }
    }

    fn is_piped(&self) -> bool {
        matches!(
            self,
            Self::Sandbox {
                has_terminal: false,
                ..
            } | Self::Held {
                has_terminal: false,
                ..
            }
        )
    }

    /// Does what the system does when a terminal is closed, or without one, when
    /// somebody presses Ctrl+C. `bwrap` would end everything at once, so it is
    /// left out.
    pub fn ask_to_end(&self) {
        let is_meant = |one: &Process| match self {
            Self::Sandbox {
                leader,
                has_terminal,
                ..
            } => {
                let id = leader.as_raw_nonzero().get();
                let is_program = one.id != id && one.parent != id;
                // Without a terminal, `bwrap` gives it a session of its own.
                is_program && (one.session == id || !has_terminal)
            }
            Self::Held { leader, .. } => one.id != leader.as_raw_nonzero().get(),
            Self::Terminal { .. } => true,
        };
        let first = if self.is_piped() {
            Signal::INT
        } else {
            Signal::HUP
        };
        // One that was stopped gets the first signal only with the second.
        for signal in [first, Signal::CONT] {
            for one in self.left().iter().filter(|one| is_meant(one)) {
                self.send(one, signal);
            }
        }
    }

    pub fn kill(&self) {
        let left = self.left();
        if let Self::Held { leader, held, .. } = self {
            let held = lock(held);
            held.end();
            for one in &left {
                if one.id == leader.as_raw_nonzero().get() {
                    // An agent can make it stand still.
                    one.send(Signal::CONT);
                } else if held.is_gone() && !held.nobody_is_left() {
                    // Nobody else ends these any more.
                    one.send(Signal::KILL);
                }
            }
            return;
        }
        // Whoever waits for another one would go on as soon as that one has ended,
        // so first all of them stand still. Not for a shell: only a sandbox ends with
        // us, so if we were killed in between, nobody would wake the rest.
        if self.is_sandbox() {
            for one in parents_first(&left) {
                self.send(one, Signal::STOP);
            }
        }
        for one in &left {
            self.send(one, Signal::KILL);
        }
    }

    fn send(&self, one: &Process, signal: Signal) {
        match self {
            Self::Sandbox { .. } | Self::Held { .. } => one.send(signal),
            Self::Terminal { send, .. } => send(one, signal),
        }
    }
}

fn lock(held: &Mutex<Held>) -> MutexGuard<'_, Held> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A parent can see that its child stands still, and go on. Numbers don't tell who
/// is older, since they start again at some point.
fn parents_first(all: &[Process]) -> Vec<&Process> {
    let ids: HashSet<i32> = all.iter().map(|one| one.id).collect();
    let mut children: HashMap<i32, Vec<&Process>> = HashMap::new();
    for one in all {
        children.entry(one.parent).or_default().push(one);
    }
    let has_no_parent = |one: &&Process| !ids.contains(&one.parent);
    let mut sorted: Vec<_> = all.iter().filter(has_no_parent).collect();
    let mut next = 0;
    while let Some(parent) = sorted.get(next) {
        sorted.extend(children.remove(&parent.id).unwrap_or_default());
        next += 1;
    }
    sorted
}

/// All in the session of a shell but what the user detached.
fn attached(leader: Pid, terminal: &Path) -> Vec<Process> {
    let mut all = members(leader);
    all.retain(|one| !one.is_detached(terminal));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_in_a_terminal_has_three_seconds_and_one_that_nobody_watches_has_ten() {
        let leader = Pid::from_raw(1).expect("a number");
        let mark = || OsString::from("made-up");
        let (watched, alone) = (
            Crew::in_sandbox(leader, mark()),
            Crew::with_pipes(leader, mark()),
        );
        assert_eq!(watched.patience(), Duration::from_secs(3));
        assert_eq!(alone.patience(), Duration::from_secs(10));
    }

    #[test]
    fn parents_come_before_their_children() {
        let one = |(id, parent)| Process {
            id,
            parent,
            session: 1,
            start: 1,
        };
        let all = [(4, 9), (3, 4), (9, 30), (5, 9), (30, 1), (7, 2)].map(one);

        let sorted: Vec<_> = parents_first(&all).iter().map(|one| one.id).collect();

        assert_eq!(sorted, [30, 7, 9, 4, 5, 3]);
    }
}
