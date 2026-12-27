//! Tells the user on the desktop when an agent needs them, also while no window of
//! cruisectl is open.

mod desktop;

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::{Sender, channel};
use tokio::time::{Instant, sleep_until};

pub use self::desktop::Desktop;
use super::Engine;
use crate::domain::{AgentCall, Caller, JiraAccount, Reason, Snapshot, agent_calls};

/// How long an agent has to need the user before they hear of it. Some states only last
/// for a moment, such as the one between two turns.
const SETTLES: Duration = Duration::from_secs(2);
/// When more than so many come at once, there is one message for all.
const MOST: usize = 3;
/// So long, an agent isn't told again for the same reason. One that stalls and works in turn
/// would never let the user alone.
const PAUSE: Duration = Duration::from_secs(2 * 60);

impl Engine {
    /// Shows them on this desktop until the engine stops.
    pub(super) async fn tell_desktop(&self, desktop: &Desktop) {
        // While the desktop takes its time, nothing piles up here. Whatever still needs the
        // user afterwards is told then.
        let (send, receive) = channel(1);
        tokio::join!(self.run_notifications(send), desktop.show_all(receive));
    }

    /// Sends a message for each agent that needs the user from now on, until the engine
    /// stops. What was so before is no news.
    pub(super) async fn run_notifications(&self, messages: Sender<String>) {
        tokio::select! {
            () = self.wait_for_stop() => {}
            () = self.notify(messages) => {}
        }
    }

    async fn notify(&self, messages: Sender<String>) {
        let mut updates = self.subscribe();
        let mut calls = Calls::new(&updates.borrow_and_update());
        // Nobody knows before the settings were read once.
        let mut is_wanted = false;
        loop {
            let next = calls.next();
            let is_due = next.is_some_and(|due| due <= Instant::now());
            let room = tokio::select! {
                // First, so that no message is about an older state.
                biased;
                changed = updates.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let now: Arc<Snapshot> = updates.borrow_and_update().clone();
                    calls.look(&now, Instant::now());
                    continue;
                }
                () = sleep_until(next.unwrap_or_else(Instant::now)), if next.is_some() && !is_due => {
                    continue;
                }
                room = messages.reserve(), if is_due => room,
            };
            // Without a reader, nobody wants to know.
            let Ok(room) = room else {
                return;
            };
            let Some(text) = calls.take(Instant::now(), |call| self.is_seen(call)) else {
                continue;
            };
            is_wanted = self.wants_notifications().await.unwrap_or(is_wanted);
            if is_wanted {
                room.send(text);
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

/// Who needs the user, and who of them wasn't told yet.
struct Calls {
    account: Option<JiraAccount>,
    /// Whether the works were read.
    has_works: bool,
    all: Vec<Known>,
    /// What was told during the last [`PAUSE`].
    told: Vec<(Caller, Reason, Instant)>,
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
            told: Vec::new(),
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
        self.told.retain(|(.., at)| *at + PAUSE > now);
        let told = &self.told;
        let after_pause = |call: &AgentCall| {
            let same = told.iter().filter(|x| (x.0, x.1) == (call.from, call.why));
            same.map(|(.., at)| *at + PAUSE).max()
        };
        let mut before = std::mem::take(&mut self.all);
        let known = |call: AgentCall| {
            if let Some(at) = before.iter().position(|known| known.call == call) {
                return before.swap_remove(at);
            }
            let is_old = has_read_works && matches!(call.from, Caller::Work(_));
            let due = (now + SETTLES).max(after_pause(&call).unwrap_or(now));
            Known {
                call,
                due: (!is_old).then_some(due),
            }
        };
        self.all = agent_calls(s).into_iter().map(known).collect();
    }

    fn next(&self) -> Option<Instant> {
        self.all.iter().filter_map(|known| known.due).min()
    }

    /// The next message, about one agent or about all if there are many. What the user
    /// sees anyway is never told.
    fn take(&mut self, now: Instant, is_seen: impl Fn(&AgentCall) -> bool) -> Option<String> {
        let is_due = |known: &&mut Known| known.due.is_some_and(|due| due <= now);
        let mut due: Vec<_> = self.all.iter_mut().filter(is_due).collect();
        due.retain_mut(|known| {
            let is_news = !is_seen(&known.call);
            if !is_news {
                known.due = None;
            }
            is_news
        });
        let count = due.len();
        let at_once = if count > MOST { count } else { 1 };
        let mut told = due.into_iter().take(at_once).map(|known| {
            known.due = None;
            self.told.push((known.call.from, known.call.why, now));
            known.call.to_string()
        });
        let first = told.next()?;
        // They are only marked once somebody looks at them.
        let others = told.count();
        Some(if others == 0 {
            first
        } else {
            format!("{count} agents need you")
        })
    }
}

#[cfg(test)]
mod tests;
