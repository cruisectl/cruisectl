//! Tells the user on the desktop when an agent needs them, when a colleague wants
//! something or has answered, and when a pipeline failed. Also while no window of cruisectl
//! is open.

mod desktop;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::mpsc::{Sender, channel};
use tokio::time::{Instant, sleep_until};

pub use self::desktop::Desktop;
use super::Engine;
use crate::config::Notifications;
use crate::domain::{Call, Caller, CallsNow, JiraAccount, Person, Reason, Snapshot, calls};

/// How long an agent has to need the user before they hear of it. Some states only last
/// for a moment, such as the one between two turns.
const SETTLES: Duration = Duration::from_secs(2);
/// When more than so many come at once, there is one message for all.
const MOST: usize = 3;
/// So long, an agent isn't told again for the same reason. One that stalls and works in turn
/// would never let the user alone.
const PAUSE: Duration = Duration::from_secs(2 * 60);
/// Pipelines of one pull request or commit that start within this time belong to the same push. When
/// several of them fail, one message is enough.
const SAME_PUSH: Duration = Duration::from_secs(2 * 60);

impl Engine {
    /// Shows them on this desktop until the engine stops.
    pub(super) async fn tell_desktop(&self, desktop: &Desktop) {
        // While the desktop takes its time, nothing piles up here. Whatever still needs the
        // user afterwards is told then.
        let (send, receive) = channel(1);
        tokio::join!(self.run_notifications(send), desktop.show_all(receive));
    }

    /// Sends a message for all that calls the user from now on, until the engine stops.
    /// What was so before is no news.
    pub(super) async fn run_notifications(&self, messages: Sender<String>) {
        tokio::select! {
            () = self.wait_for_stop() => {}
            () = self.notify(messages) => {}
        }
    }

    async fn notify(&self, messages: Sender<String>) {
        let mut updates = self.subscribe();
        let mut calls = Calls::new(&updates.borrow_and_update(), Timestamp::now());
        // Nobody knows before the settings were read once.
        let mut wanted = Notifications::all(false);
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
            wanted = self.wanted_notifications().await.unwrap_or(wanted);
            // Reading the settings can take a while.
            if updates.has_changed().unwrap_or(false) {
                let now = updates.borrow_and_update().clone();
                calls.look(&now, Instant::now());
            }
            let is_no_use = |call: &Call| self.is_seen(call) || !wanted.wants(call.why.kind());
            if let Some(text) = calls.take(Instant::now(), is_no_use) {
                room.send(text);
            }
        }
    }

    /// Whether the user has the agent before them.
    fn is_seen(&self, call: &Call) -> bool {
        match call.from {
            Caller::Session(id) => self.terminals().has_focus(id),
            Caller::Work(_) | Caller::Pr(_) | Caller::Commit(..) => false,
        }
    }
}

/// What calls the user, and what of it wasn't told yet.
struct Calls {
    account: Option<JiraAccount>,
    /// The last one that was known.
    github_me: Option<Person>,
    /// Whether the works were read.
    has_works: bool,
    all: Vec<Known>,
    /// What was told during the last [`PAUSE`].
    told: Vec<(Caller, Reason, Instant)>,
    /// GitHub is read some time after the start, and then again and again. What happened
    /// before this time is old, whenever it gets here.
    begin: Timestamp,
    /// The newest of each kind that GitHub told of. It stays when the call is gone, since
    /// data can be missing once and come back.
    newest: HashMap<(Caller, Reason), Timestamp>,
    /// Whose pipelines were going on.
    under_way: HashSet<Caller>,
}

struct Known {
    call: Call,
    /// When to tell it. `None` if it was told, or if there is no need to.
    due: Option<Instant>,
}

impl Calls {
    fn new(s: &Snapshot, begin: Timestamp) -> Self {
        let mut new = Self {
            account: s.account.clone(),
            github_me: s.github_me.clone(),
            has_works: s.works.is_some(),
            all: Vec::new(),
            told: Vec::new(),
            begin,
            newest: HashMap::new(),
            under_way: HashSet::new(),
        };
        new.look(s, Instant::now());
        for known in &mut new.all {
            known.due = None;
        }
        new
    }

    fn look(&mut self, s: &Snapshot, now: Instant) {
        // Those of another account may have waited for long.
        let is_other_account = self.account != s.account;
        let is_other_login = self.is_other_login(s);
        let has_read_works = s.works.is_some() && !self.has_works;
        self.account.clone_from(&s.account);
        self.has_works = s.works.is_some();
        self.told.retain(|(.., at)| *at + PAUSE > now);

        let CallsNow { all, under_way } = calls(s);
        let mut before = std::mem::take(&mut self.all);
        for call in all {
            let is_same =
                |known: &Known| (&known.call.from, known.call.why) == (&call.from, call.why);
            let old = before.iter().position(is_same);
            let old = old.map(|at| before.swap_remove(at));
            let is_old = if call.from.is_agent() {
                is_other_account || (has_read_works && matches!(call.from, Caller::Work(_)))
            } else {
                !self.is_new_on_github(&call, old.is_some()) || is_other_login
            };
            let is_the_same = old.as_ref().is_some_and(|old| old.call == call);
            let due = if is_old || is_the_same {
                old.and_then(|old| old.due)
            } else {
                Some((now + SETTLES).max(self.end_of_pause(&call).unwrap_or(now)))
            };
            self.all.push(Known { call, due });
        }
        self.under_way = under_way;
    }

    /// The login is unknown for a while after the start, and after a logout.
    fn is_other_login(&mut self, s: &Snapshot) -> bool {
        let Some(me) = &s.github_me else {
            return false;
        };
        let before = self.github_me.replace(me.clone());
        before.is_some_and(|before| before.id != me.id)
    }

    /// Whether nobody could have heard of it yet.
    fn is_new_on_github(&mut self, call: &Call, was_there: bool) -> bool {
        let is_pipeline = call.why == Reason::Pipeline;
        // Only the start of a pipeline is known. If it was seen going on, it failed later.
        let has_just_failed = is_pipeline && self.under_way.contains(&call.from);
        let key = (call.from.clone(), call.why);
        let last = self.newest.get(&key).copied();
        let same = if is_pipeline {
            SAME_PUSH
        } else {
            Duration::ZERO
        };
        if last.is_some_and(|last| call.since <= last + same) {
            return false;
        }
        self.newest.insert(key, call.since);
        // A review that is wanted is wanted once, and GitHub doesn't always say since when.
        let is_wanted_already = call.why == Reason::YourReview && was_there;
        !is_wanted_already && (call.since > self.begin || has_just_failed)
    }

    /// When the same may be told again.
    fn end_of_pause(&self, call: &Call) -> Option<Instant> {
        let same = |x: &&(Caller, Reason, Instant)| (&x.0, x.1) == (&call.from, call.why);
        let told = self.told.iter().filter(same);
        told.map(|(.., at)| *at + PAUSE).max()
    }

    fn next(&self) -> Option<Instant> {
        self.all.iter().filter_map(|known| known.due).min()
    }

    /// The next message, about one call or about all if there are many. What is of no use
    /// now is never told, also not later.
    fn take(&mut self, now: Instant, is_no_use: impl Fn(&Call) -> bool) -> Option<String> {
        let is_due = |known: &&mut Known| known.due.is_some_and(|due| due <= now);
        let mut due: Vec<_> = self.all.iter_mut().filter(is_due).collect();
        due.retain_mut(|known| {
            let is_news = !is_no_use(&known.call);
            if !is_news {
                known.due = None;
            }
            is_news
        });
        let count = due.len();
        let at_once = if count > MOST { count } else { 1 };
        let all_agents = due.iter().all(|known| known.call.from.is_agent());
        let who = if all_agents { "agents" } else { "things" };
        let mut told = due.into_iter().take(at_once).map(|known| {
            known.due = None;
            self.told
                .push((known.call.from.clone(), known.call.why, now));
            known.call.to_string()
        });
        let first = told.next()?;
        // They are only marked once somebody looks at them.
        let others = told.count();
        Some(if others == 0 {
            first
        } else {
            format!("{count} {who} need you")
        })
    }
}

#[cfg(test)]
mod tests;
