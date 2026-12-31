//! Which programs belong to an agent, by what the system itself knows about them.
//!
//! The rules of the sandbox alone would do, since its signals reach nobody else. But with a
//! mistake in them, or in a later macOS, a signal to all would end everything of the user. So
//! nobody gets one for whom nothing but the sandbox speaks, as long as the system can say more:
//!
//! - Who was there before the agent is never asked, let alone ended.
//! - Who comes from the agent, or is in a session that it began, is its own. No program can
//!   change from whom it comes, or enter the session of a stranger.
//! - Who comes from another program that still runs is a stranger. So is who shares the
//!   session of the first program of the system, as the apps that the user opens do.
//!
//! One case is left: a program with a session of its own that comes from the first program. That
//! can be one of the agent, whose parent ended before anybody looked, or a service that an app
//! has asked for since. Only there the sandbox decides, and only as long as it hasn't shown us
//! any stranger. The holder also makes sure before each signal that it still refuses the engine.

use std::collections::{BTreeMap, BTreeSet};

use rustix::process::Pid;

use crate::family::Process;

/// The first program of the system. It gets all whose parents have ended.
const FIRST: i32 = 1;

/// What the system says if we ask for a program.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    not(any(test, target_os = "macos")),
    expect(dead_code, reason = "only macOS answers")
)]
pub enum Answer {
    One(Process),
    /// The sandbox doesn't let us ask.
    Refused,
    /// It has ended, or it isn't quite there yet.
    Nobody,
}

/// Those of the agent at one moment.
#[derive(Default)]
pub struct Found {
    pub ours: Vec<Process>,
    /// Whether it is clear for everybody else that they are none of its programs.
    pub are_all: bool,
}

impl Found {
    pub fn ids(&self) -> impl Iterator<Item = Pid> {
        self.ours.iter().filter_map(|one| Pid::from_raw(one.id))
    }
}

pub struct Ours {
    /// This program.
    me: i32,
    /// Each is asked only once, so that the system doesn't have to refuse the same all the time.
    strangers: BTreeSet<i32>,
    known: BTreeMap<i32, Process>,
    sessions: BTreeSet<i32>,
    /// Whether the sandbox has shown us a stranger.
    is_open: bool,
}

impl Ours {
    /// `there` are the numbers of all programs before the agent starts. This one has to lead its
    /// session.
    pub fn new(me: i32, there: impl IntoIterator<Item = i32>) -> Self {
        Self {
            me,
            strangers: there.into_iter().filter(|id| *id != me).collect(),
            known: BTreeMap::new(),
            sessions: BTreeSet::from([me]),
            is_open: false,
        }
    }

    /// Those of the agent among all that are there now.
    pub fn among(&mut self, there: &[i32], ask: impl Fn(i32) -> Answer) -> Found {
        let there: BTreeSet<_> = there.iter().copied().collect();
        // Somebody else can get the number later.
        self.strangers.retain(|id| there.contains(id));
        let mut seen = BTreeMap::new();
        for id in there {
            if id == self.me || self.strangers.contains(&id) {
                continue;
            }
            match ask(id) {
                Answer::One(one) => {
                    seen.insert(id, one);
                }
                Answer::Refused => {
                    self.strangers.insert(id);
                }
                Answer::Nobody => {}
            }
        }
        self.known.retain(|id, one| {
            let now = seen.get(id);
            now.is_some_and(|now| now.start == one.start)
        });
        // The number of a session can go to a stranger once nobody is in it any more, also
        // between two looks. So only somebody who is still known speaks for it.
        let known: Vec<_> = self.known.keys().filter_map(|id| seen.get(id)).collect();
        let is_in_use = |id: &i32| *id == self.me || known.iter().any(|one| one.session == *id);
        self.sessions.retain(is_in_use);
        while self.learn(&seen) {}
        let readable = seen.len();
        let mut ours: Vec<_> = Vec::new();
        let mut unclear = Vec::new();
        for (id, one) in seen {
            if self.known.contains_key(&id) {
                ours.push(one);
            } else if one.parent == FIRST && one.session != FIRST {
                unclear.push(one);
            } else if one.parent == FIRST || self.strangers.contains(&one.parent) {
                self.is_open = true;
            }
        }
        if !self.is_open {
            ours.append(&mut unclear);
        }
        // One whose parent has just ended belongs to nobody for a moment.
        let are_all = ours.len() == readable;
        Found { ours, are_all }
    }

    /// Whether somebody has turned out to belong to the agent.
    fn learn(&mut self, seen: &BTreeMap<i32, Process>) -> bool {
        let before = self.known.len();
        for (id, one) in seen {
            let is_strangers = one.parent != FIRST && self.strangers.contains(&one.parent);
            let is_ours = one.parent == self.me
                || self.known.contains_key(&one.parent)
                || self.sessions.contains(&one.session);
            if is_ours && !is_strangers && !self.known.contains_key(id) {
                self.known.insert(*id, *one);
                // Else it is in the session of somebody else.
                if one.session == *id {
                    self.sessions.insert(*id);
                }
            }
        }
        self.known.len() > before
    }
}
