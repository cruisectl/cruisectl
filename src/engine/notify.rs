//! Tells the user on the desktop and in cruisectl when an agent needs them, when a colleague
//! wants something or has answered, and when a pipeline failed. On the desktop also while no
//! window of cruisectl is open.

mod desktop;
mod sound;
mod windows;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::{Timestamp, ZonedDateTime};
use tokio::sync::mpsc::{Sender, UnboundedSender, channel, unbounded_channel};
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};

pub use self::desktop::Desktop;
pub use self::sound::Speaker;
pub(super) use self::windows::{WindowNews, no_news_yet};
use super::Engine;
use crate::config::{Notifications, Play, Quiet, Sounds};
use crate::domain::{
    Call, Caller, CallsNow, Cause, Failures, JiraAccount, Kind, Person, Pipeline, Reason, Repo,
    Sha, Snapshot, calls,
};

/// How long an agent has to need the user before they hear of it. Some states only last
/// for a moment, such as the one between two turns.
const SETTLES: Duration = Duration::from_secs(2);
/// When more than so many come at once, there is one message for all.
const MOST: usize = 3;
/// So long, an agent isn't told again for the same reason. One that stalls and works in turn
/// would never let the user alone.
const PAUSE: Duration = Duration::from_secs(2 * 60);

/// What the desktop shows.
#[derive(Debug, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    /// Whether cruisectl makes the sounds, also if there is none for this one.
    pub has_our_sounds: bool,
}

impl Engine {
    /// Shows them on this desktop until the engine stops.
    pub(super) async fn tell_desktop(&self, desktop: &Desktop, speaker: &Speaker) {
        // While the desktop takes its time, nothing piles up here. Whatever still needs the
        // user afterwards is told then.
        let (send, receive) = channel(1);
        let (play, sounds) = unbounded_channel();
        tokio::join!(
            self.run_notifications(send, play),
            desktop.show_all(receive),
            speaker.play_all(sounds)
        );
    }

    /// Sends a message for all that calls the user from now on, until the engine stops.
    /// What was so before is no news.
    pub(super) async fn run_notifications(
        &self,
        messages: Sender<Message>,
        sounds: UnboundedSender<Play>,
    ) {
        tokio::select! {
            () = self.wait_for_stop() => {}
            () = self.notify(messages, sounds) => {}
        }
    }

    async fn notify(&self, messages: Sender<Message>, sounds: UnboundedSender<Play>) {
        let mut listener = Listener::new(self);
        // Without a reader, nobody wants to know.
        let messages = &messages;
        let room = || async move { messages.reserve().await.ok() };
        while let Some(room) = listener.wait(room).await {
            let is_quiet = |quiet: Quiet| quiet.contains(ZonedDateTime::now().time());
            let told = listener.take(|wanted| wanted.quiet.is_some_and(is_quiet));
            if let Some(Told { text, kinds, .. }) = told.await {
                let wanted = &listener.wanted.1;
                if let Some(sound) = wanted.for_all(&kinds) {
                    // Without a speaker, the message still counts.
                    let _ = sounds.send(sound);
                }
                room.send(Message {
                    text,
                    has_our_sounds: wanted.are_on(),
                });
            }
        }
    }

    /// Whether the user has the agent before them.
    fn is_seen(&self, call: &Call) -> bool {
        match call.from {
            Caller::Session(id) => self.terminals().has_focus(id),
            Caller::Work(_) | Caller::Pr(_) | Caller::DefaultBranch(_) => false,
        }
    }
}

/// Hears of all that calls the user from now on. What was so before is no news.
struct Listener<'a> {
    engine: &'a Engine,
    updates: watch::Receiver<Arc<Snapshot>>,
    calls: Calls,
    /// What the settings said last.
    wanted: (Notifications, Sounds),
}

impl<'a> Listener<'a> {
    fn new(engine: &'a Engine) -> Self {
        let mut updates = engine.subscribe();
        let calls = Calls::new(&updates.borrow_and_update(), Timestamp::now());
        Self {
            engine,
            updates,
            calls,
            // Nobody knows before the settings were read once.
            wanted: (Notifications::all(false), Sounds::default()),
        }
    }

    /// Waits until something is due and there is room for it. `None` if nobody wants to know
    /// any more.
    async fn wait<R, F>(&mut self, room: impl Fn() -> F) -> Option<R>
    where
        F: Future<Output = Option<R>>,
    {
        loop {
            let next = self.calls.next();
            let is_due = next.is_some_and(|due| due <= Instant::now());
            tokio::select! {
                // First, so that no message is about an older state.
                biased;
                changed = self.updates.changed() => {
                    if changed.is_err() {
                        return None;
                    }
                    self.look();
                }
                () = sleep_until(next.unwrap_or_else(Instant::now)), if next.is_some() && !is_due => {}
                room = room(), if is_due => return room,
            }
        }
    }

    /// The next message, unless the settings keep all back now. Call this only when there is
    /// room, because the user can change their mind while the reader takes its time.
    async fn take(&mut self, is_kept_back: impl Fn(&Notifications) -> bool) -> Option<Told> {
        if let Some(wanted) = self.engine.wanted_notifications().await {
            self.wanted = wanted;
        }
        // That can take a while too.
        if self
            .updates
            .has_changed()
            .is_ok_and(|has_changed| has_changed)
        {
            self.look();
        }
        let (engine, wanted) = (self.engine, &self.wanted.0);
        let is_quiet = engine.is_muted() || is_kept_back(wanted);
        let is_no_use =
            |call: &Call| is_quiet || engine.is_seen(call) || !wanted.wants(call.why.kind());
        self.calls.take(Instant::now(), is_no_use)
    }

    fn look(&mut self) {
        let now: Arc<Snapshot> = self.updates.borrow_and_update().clone();
        self.calls.look(&now, Instant::now(), Timestamp::now());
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
    /// When the engine started.
    begin: Timestamp,
    /// Since when each repo is read with this login, but not before the start. What
    /// happened there before is old, whenever it gets here.
    read: HashMap<String, Timestamp>,
    /// The newest of each kind that was told. It stays when the call is gone, since data
    /// can be missing once and come back.
    newest: HashMap<(Caller, Reason), Timestamp>,
    /// By what fails or is fine there. Those that are missing now stay as they were.
    pipelines: HashMap<(Caller, String), Seen>,
}

struct Known {
    call: Call,
    /// When to tell it. `None` if it was told, or if there is no need to.
    due: Option<Instant>,
    /// Whether it was in a sound already, together with another one.
    is_heard: bool,
}

struct Told {
    text: String,
    /// Whose data it is about.
    account: Option<JiraAccount>,
    /// `None` if it is about more than one.
    cause: Option<Cause>,
    /// What is new to the ear. More than the text is about if more is due.
    kinds: Vec<Kind>,
}

/// How a pipeline stood when it was seen last.
#[derive(PartialEq, Eq)]
enum Seen {
    /// This engine has read it itself, so it fails afterwards.
    Fine,
    /// Until it is fine again, another failure is no news.
    /// The commit is the one that it failed for first.
    Red(Sha, News, Failures),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum News {
    Old,
    Waits,
    Told,
    /// The user didn't want to hear of these failures. Of another one they may.
    Dropped,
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
            read: HashMap::new(),
            newest: HashMap::new(),
            pipelines: HashMap::new(),
        };
        new.look(s, Instant::now(), begin);
        let due = new.all.iter_mut().filter(|known| known.due.is_some());
        let due: Vec<Call> = due
            .map(|known| {
                known.due = None;
                known.call.clone()
            })
            .collect();
        for call in &due {
            new.settle(call, News::Told);
        }
        new
    }

    /// `clock` is the same moment as `now`, to compare with what GitHub says.
    fn look(&mut self, s: &Snapshot, now: Instant, clock: Timestamp) {
        // Those of another account may have waited for long.
        let is_other_account = self.account != s.account;
        let has_read_works = s.works.is_some() && !self.has_works;
        self.account.clone_from(&s.account);
        self.has_works = s.works.is_some();
        self.told.retain(|(.., at)| *at + PAUSE > now);
        self.look_at_repos(s, clock);

        let CallsNow { mut all, pipelines } = calls(s);
        all.extend(self.failures(s, pipelines));
        let mut before = std::mem::take(&mut self.all);
        for call in all {
            let is_same =
                |known: &Known| (&known.call.from, known.call.why) == (&call.from, call.why);
            let old = before.iter().position(is_same);
            let old = old.map(|at| before.swap_remove(at));
            let is_the_same = old.as_ref().is_some_and(|old| old.call == call);
            let is_heard = old.as_ref().is_some_and(|old| old.is_heard);
            let due = old.and_then(|old| old.due);
            let was_due = due.is_some();
            let new_due = || Some((now + SETTLES).max(self.end_of_pause(&call).unwrap_or(now)));
            let due = if call.from.is_agent() {
                let is_old =
                    is_other_account || (has_read_works && matches!(call.from, Caller::Work(_)));
                if is_old || is_the_same {
                    due
                } else {
                    new_due()
                }
            } else if self.is_news(&call) {
                // Another one of the same kind doesn't put it off.
                due.or_else(new_due)
            } else {
                None
            };
            self.all.push(Known {
                call,
                due,
                is_heard: is_heard && was_due,
            });
        }
    }

    /// Notes since when each repo is read. With another login, all begins anew.
    fn look_at_repos(&mut self, s: &Snapshot, clock: Timestamp) {
        // The login is unknown for a while after the start, and after a logout.
        if let Some(me) = &s.github_me {
            let before = self.github_me.replace(me.clone());
            if before.is_some_and(|before| before.id != me.id) {
                self.read.clear();
                self.newest.clear();
                self.pipelines.clear();
            }
        }
        // One that was taken out of the settings can come back much later.
        self.read
            .retain(|id, _| s.repos.iter().any(|repo| repo.id == *id));
        let is_read = |repo: &&Repo| repo.knows_prs || repo.synced_at.is_some();
        for repo in s.repos.iter().filter(is_read) {
            self.read.entry(repo.id.clone()).or_insert(clock);
        }
    }

    /// Whether nobody could have heard of it yet.
    fn is_news(&self, call: &Call) -> bool {
        if call.why == Reason::Pipeline {
            // Only those that wait to be told call at all.
            return true;
        }
        let told = self.newest.get(&(call.from.clone(), call.why));
        self.is_since_begin(&call.from, call.since) && told.is_none_or(|told| call.since > *told)
    }

    fn is_since_begin(&self, from: &Caller, at: Timestamp) -> bool {
        let begin = from.repo().and_then(|repo| self.read.get(repo));
        begin.is_some_and(|begin| at > *begin)
    }

    /// Notes how the pipelines stand. Those that failed and still have to be told call the
    /// user, once for each pull request or default branch.
    fn failures(&mut self, s: &Snapshot, pipelines: Vec<Pipeline>) -> Vec<Call> {
        let is_read_now = |caller: &Caller| {
            // The saved data of the last time are shown until GitHub has answered.
            let repo = s
                .repos
                .iter()
                .find(|x| Some(x.id.as_str()) == caller.repo());
            let synced = repo.and_then(|repo| repo.synced_at);
            synced.is_some_and(|at| at > self.begin)
        };
        let mut all: Vec<Call> = Vec::new();
        for pipeline in pipelines {
            let Pipeline {
                from,
                about,
                what,
                commit,
                failed,
            } = pipeline;
            let key = (from, what);
            let Some(failed) = failed else {
                if is_read_now(&key.0) {
                    self.pipelines.insert(key, Seen::Fine);
                } else {
                    self.pipelines.remove(&key);
                }
                continue;
            };
            let is_late = failed
                .since
                .is_some_and(|since| self.is_since_begin(&key.0, since));
            let (was_red, is_new) = match self.pipelines.get(&key) {
                // GitHub only says when it started, but it was seen before it failed.
                Some(Seen::Fine) => (false, true),
                // All that runs for a commit of a pull request is one here, and the user
                // has heard nothing of it yet.
                Some(Seen::Red(_, News::Old, _)) if matches!(key.0, Caller::Pr(_)) => {
                    (!is_late, is_late)
                }
                Some(Seen::Red(_, News::Dropped, before)) if matches!(key.0, Caller::Pr(_)) => {
                    let is_new = failed.has_more_than(before);
                    (!is_new, is_new)
                }
                Some(Seen::Red(..)) => (true, false),
                None => (false, is_late),
            };
            if !was_red {
                let news = if !is_new {
                    News::Old
                } else if self.was_told_of(&key.0, &commit) {
                    News::Told
                } else {
                    News::Waits
                };
                self.pipelines
                    .insert(key.clone(), Seen::Red(commit, news, failed));
            } else if let Some(Seen::Red(_, News::Waits, known)) = self.pipelines.get_mut(&key) {
                *known = failed;
            }
            let waits = |seen: &Seen| matches!(seen, Seen::Red(_, News::Waits, _));
            let is_first = all.iter().all(|call| call.from != key.0);
            if is_first && self.pipelines.get(&key).is_some_and(waits) {
                all.push(Call {
                    from: key.0,
                    about,
                    agent: None,
                    why: Reason::Pipeline,
                    since: failed.since.unwrap_or(self.begin),
                });
            }
        }
        all
    }

    /// Whether the user has heard that something else fails for this commit, and it still
    /// does. A push can fail in many places.
    fn was_told_of(&self, caller: &Caller, commit: &Sha) -> bool {
        let mut own = self
            .pipelines
            .iter()
            .filter(|((from, _), _)| from == caller);
        own.any(|(_, seen)| matches!(seen, Seen::Red(of, News::Told, _) if of == commit))
    }

    /// It is no news any more: the user knows it from now on, or didn't want to hear of it.
    fn settle(&mut self, call: &Call, news: News) {
        if call.from.is_agent() {
            return;
        }
        if call.why != Reason::Pipeline {
            self.newest
                .insert((call.from.clone(), call.why), call.since);
            return;
        }
        let own = self.pipelines.iter_mut();
        for (_, seen) in own.filter(|((from, _), _)| *from == call.from) {
            if let Seen::Red(_, known @ News::Waits, _) = seen {
                *known = news;
            }
        }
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
    fn take(&mut self, now: Instant, is_no_use: impl Fn(&Call) -> bool) -> Option<Told> {
        let is_due = |known: &&mut Known| known.due.is_some_and(|due| due <= now);
        let due = self.all.iter_mut().filter(is_due);
        let (no_use, mut due): (Vec<_>, Vec<_>) = due.partition(|known| is_no_use(&known.call));
        let no_use = no_use.into_iter().map(|known| {
            known.due = None;
            known.call.clone()
        });
        let no_use: Vec<Call> = no_use.collect();
        let count = due.len();
        let at_once = if count > MOST { count } else { 1 };
        let all_agents = due.iter().all(|known| known.call.from.is_agent());
        let who = if all_agents { "agents" } else { "things" };
        let new = due.iter_mut().filter(|known| !known.is_heard);
        let kinds = new.map(|known| {
            known.is_heard = true;
            known.call.why.kind()
        });
        let kinds: Vec<Kind> = kinds.collect();
        let told = due.into_iter().take(at_once).map(|known| {
            known.due = None;
            known.call.clone()
        });
        let told: Vec<Call> = told.collect();
        for call in &no_use {
            self.settle(call, News::Dropped);
        }
        for call in &told {
            self.told.push((call.from.clone(), call.why, now));
            self.settle(call, News::Told);
        }
        let (text, cause) = match &told[..] {
            [] => return None,
            [call] => (call.to_string(), Some(call.cause())),
            _ => (format!("{count} {who} need you"), None),
        };
        Some(Told {
            text,
            account: self.account.clone(),
            cause,
            kinds,
        })
    }
}

#[cfg(test)]
mod tests;
