//! Tells the user on the desktop when an agent needs them, also while no window of
//! cruisectl is open.

mod desktop;

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedSender;
use tokio::time::{Instant, sleep_until};

pub use self::desktop::Desktop;
use super::Engine;
use crate::domain::{AgentCall, Caller, JiraAccount, Snapshot, agent_calls};

/// How long an agent has to need the user before they hear of it. Some states only last
/// for a moment, such as the one between two turns.
const SETTLES: Duration = Duration::from_secs(2);
/// When more than so many come at once, there is one message for all.
const MOST: usize = 3;

impl Engine {
    /// Sends a message for each agent that needs the user from now on, until the engine
    /// stops. What was so before is no news.
    pub(super) async fn run_notifications(&self, messages: UnboundedSender<String>) {
        tokio::select! {
            () = self.wait_for_stop() => {}
            () = self.notify(messages) => {}
        }
    }

    async fn notify(&self, messages: UnboundedSender<String>) {
        let mut updates = self.subscribe();
        let mut calls = Calls::new(&updates.borrow_and_update());
        // Nobody knows before the settings were read once.
        let mut is_wanted = false;
        loop {
            let next = calls.next();
            tokio::select! {
                changed = updates.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let now: Arc<Snapshot> = updates.borrow_and_update().clone();
                    calls.look(&now, Instant::now());
                    continue;
                }
                () = sleep_until(next.unwrap_or_else(Instant::now)), if next.is_some() => {}
            }
            let mut due = calls.take_due(Instant::now());
            due.retain(|call| !self.is_seen(call));
            if due.is_empty() {
                continue;
            }
            is_wanted = self.wants_notifications().await.unwrap_or(is_wanted);
            if is_wanted {
                for text in texts(&due) {
                    // Without a reader, nobody wants to know.
                    let _ = messages.send(text);
                }
            }
        }
    }

    /// Whether the user has the agent before them.
    fn is_seen(&self, call: &AgentCall) -> bool {
        match call.from {
            Caller::Session(id) => self.terminals().has_focus(id),
            Caller::Work(_) => false,
        }
    }
}

fn texts(calls: &[AgentCall]) -> Vec<String> {
    if calls.len() > MOST {
        return vec![format!("{} agents need you", calls.len())];
    }
    calls.iter().map(ToString::to_string).collect()
}

/// Who needs the user, and who of them wasn't told yet.
struct Calls {
    account: Option<JiraAccount>,
    /// Whether the works were read.
    has_works: bool,
    all: Vec<Known>,
}

struct Known {
    call: AgentCall,
    /// When to tell it. `None` if it was told, or if there is no need to.
    due: Option<Instant>,
}

impl Calls {
    fn new(s: &Snapshot) -> Self {
        let known = |call| Known { call, due: None };
        Self {
            account: s.account.clone(),
            has_works: s.works.is_some(),
            all: agent_calls(s).into_iter().map(known).collect(),
        }
    }

    fn look(&mut self, s: &Snapshot, now: Instant) {
        if self.account != s.account {
            // The agents of another account, who may have waited for long.
            *self = Self::new(s);
            return;
        }
        let has_read_works = s.works.is_some() && !self.has_works;
        self.has_works = s.works.is_some();
        let mut before = std::mem::take(&mut self.all);
        let known = |call: AgentCall| {
            if let Some(at) = before.iter().position(|known| known.call == call) {
                return before.swap_remove(at);
            }
            let is_old = has_read_works && matches!(call.from, Caller::Work(_));
            Known {
                call,
                due: (!is_old).then(|| now + SETTLES),
            }
        };
        self.all = agent_calls(s).into_iter().map(known).collect();
    }

    fn next(&self) -> Option<Instant> {
        self.all.iter().filter_map(|known| known.due).min()
    }

    fn take_due(&mut self, now: Instant) -> Vec<AgentCall> {
        let is_due = |known: &&mut Known| known.due.is_some_and(|due| due <= now);
        let due = self.all.iter_mut().filter(is_due);
        due.map(|known| {
            known.due = None;
            known.call.clone()
        })
        .collect()
    }
}

#[cfg(test)]
mod tests;
