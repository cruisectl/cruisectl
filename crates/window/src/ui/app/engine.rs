//! The connection to the engine: its loss, a restart and its end.

use super::new_story;
use super::posts::{self, ReportHours};
use super::questions::{Question, Running};
use super::{App, Effect, Note, around};
use crate::domain::Snapshot;
use crate::protocol::{PROTOCOL, ToEngine};
use crate::ui::screens::detail::Detail;
use crate::ui::text::clean;

const UNKNOWN_RESULT: &str = "The result of a change is unknown. The next sync will show it.";
const UNKNOWN_DEED: &str = "Nobody knows yet whether this worked. Look at it on GitHub before you \
    send it again.";
const AFRESH: &str = "The demo started afresh, so your changes are gone.";

/// The connection to the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Engine {
    Connected,
    Stopped,
    /// The same, but without a goodbye, so nobody has stopped it.
    BrokeOff,
    /// A new one is on its way. The old one may have to finish first.
    Starting,
    /// A new one was not ready in time. By now it may be, but only another try
    /// finds it.
    Late,
    /// Connected, but it speaks another protocol and can only be stopped.
    OtherVersion,
}

/// Whether the user knows with which stories agents go on after a start of the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WorksNews {
    /// Another window has said so, or this one.
    Known,
    ToTell,
}

/// Whether to offer a restart, since the engine is of another version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RestartOffer {
    Nothing,
    /// As soon as nothing runs in it. `told` is what the user has read about that.
    Later {
        told: Option<NotYet>,
    },
}

/// Why no restart is offered yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotYet {
    Busy,
    /// Nobody can see what agents do in it.
    Unseen,
}

impl App {
    /// Somebody has stopped the engine, or it has ended by itself in good order, as
    /// without its socket.
    /// During a restart it only means the old engine, so it is ignored then.
    pub(super) fn on_goodbye(&mut self) {
        if self.front.engine != Engine::Starting {
            self.lose_engine(Engine::Stopped);
        }
    }

    /// The connection is gone, which also follows a goodbye.
    pub fn on_disconnect(&mut self) {
        if matches!(self.front.engine, Engine::Connected | Engine::OtherVersion) {
            self.lose_engine(Engine::BrokeOff);
        }
    }

    /// The restart led to a new engine, not back to one that was running.
    pub fn on_new_engine(&mut self) {
        self.on_started_engine();
        if self.demo {
            self.front.messages.inform(AFRESH);
        }
    }

    /// This window has started the engine.
    pub fn on_started_engine(&mut self) {
        self.works_news = WorksNews::ToTell;
    }

    /// Says once what agents do by themselves after a start of the engine, as soon
    /// as it is known and nothing else is said.
    pub(super) fn tell_works(&mut self) {
        let snapshot = self
            .snapshot
            .as_ref()
            .filter(|_| self.works_news == WorksNews::ToTell);
        let Some(snapshot) = snapshot.filter(|snapshot| snapshot.works.is_some()) else {
            return;
        };
        match snapshot.works_at_start() {
            None => self.works_news = WorksNews::Known,
            Some(text) if !self.front.messages.has_news() => {
                self.works_news = WorksNews::Known;
                self.front.messages.inform(&text);
            }
            Some(_) => {}
        }
    }

    /// The engine could not be restarted; `why` is for the user.
    pub fn on_failed_restart(&mut self, why: &str) {
        self.lose_engine(Engine::Stopped);
        self.front.messages.fail(why);
    }

    /// A new engine isn't ready yet, but goes on starting.
    pub fn on_late_engine(&mut self) {
        self.lose_engine(Engine::Late);
        // The next try finds it running, as if it had been there before.
        self.on_started_engine();
    }

    pub(super) fn on_welcome(&mut self, protocol: u32, version: &str, busy: usize) {
        if let RestartOffer::Later { told: Some(told) } = self.offer {
            // It was about the engine before this one.
            self.front.messages.take_back(&self.why_later(told));
        }
        self.front.engine = if protocol == PROTOCOL {
            Engine::Connected
        } else {
            Engine::OtherVersion
        };
        new_story::find_engine(&mut self.front);
        posts::find_engine(&mut self.front);
        self.undo = None;
        self.on_screen = None;
        self.busy = Some(busy);
        self.engine_version = version.into();
        self.front.note = self.front.note.filter(|note| *note != Note::NoEngine);
        self.offer = RestartOffer::Nothing;
        if protocol != PROTOCOL {
            self.ask_to_replace(&Running::Count(busy));
        } else if version != env!("CARGO_PKG_VERSION") {
            self.offer = RestartOffer::Later { told: None };
        }
    }

    /// Why a restart has to wait, if it does.
    pub(super) fn not_yet(&self) -> Option<NotYet> {
        match self.snapshot.as_ref().and_then(Snapshot::is_busy) {
            Some(false) => None,
            Some(true) => Some(NotYet::Busy),
            None => Some(NotYet::Unseen),
        }
    }

    /// Asks for the restart once nothing runs in the engine, and says before why it waits.
    pub(super) fn offer_when_idle(&mut self) {
        let RestartOffer::Later { told } = self.offer else {
            return;
        };
        let why = self.not_yet();
        if why.is_some() && why == told {
            return;
        }
        if let Some(told) = told {
            self.front.messages.take_back(&self.why_later(told));
        }
        match why {
            None => {
                self.offer = RestartOffer::Nothing;
                let question = Question::restart(&self.engine_version);
                self.front.ask_later(question);
            }
            Some(why) if !self.front.messages.has_news() => self.offer_later(why),
            Some(_) => {}
        }
    }

    pub(super) fn offer_later(&mut self, why: NotYet) {
        self.offer = RestartOffer::Later { told: Some(why) };
        self.front.messages.inform(&self.why_later(why));
    }

    /// Fits into 80 columns. Which one is newer doesn't matter: a window can be older than
    /// the engine too.
    fn why_later(&self, why: NotYet) -> String {
        let engine = clean(&self.engine_version);
        let mine = env!("CARGO_PKG_VERSION");
        let end = match why {
            NotYet::Busy => "A restart is offered once nothing runs.",
            NotYet::Unseen => "To restart it, stop it with :shutdown.",
        };
        format!("The engine is {engine}, this is {mine}. {end}")
    }

    /// Whatever was asked is lost with the connection, and nobody will say what
    /// became of the changes on their way.
    fn lose_engine(&mut self, engine: Engine) {
        self.front.engine = engine;
        self.lose_story_answers();
        let mut hours = ReportHours::of(&mut self.pages, &self.looks);
        self.posts.lose_answers(&mut hours, &mut around!(self));
        self.sprints.lose_answers(&mut self.front);
        self.agent_part().lose_answers();
        let pushes = std::mem::take(&mut self.agents.pushes);
        self.deed_part().lose_pushes(pushes);
        self.to_open.lose_answer();
        if self.deeds.is_under_way() {
            self.front.messages.fail(UNKNOWN_DEED);
        }
        match self.sent.len() {
            0 => {}
            1 => self.front.messages.fail(UNKNOWN_RESULT),
            many => self.front.messages.fail(&format!(
                "The results of {many} changes are unknown. The next sync will show them."
            )),
        }
        self.sent.clear();
        self.lose_works();
        self.saved_work.lose_answers(&mut self.front);
        self.merges.lose_answers(&mut self.front);
        self.deed_part().lose();
        self.undo = None;
        self.panes.lose(&mut self.front.messages);
        self.take_story_out();
        let others = self.panes.other_stories_and_ways_mut();
        let details = self.way.stories_mut().chain(&mut self.detail).chain(others);
        details.for_each(Detail::forget_questions);
        self.looks.forget_question();
        if let Some(top) = &mut self.on_top {
            top.looks_mut().forget_question();
        }
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.pending.clear();
            snapshot.putting_back.clear();
            snapshot.under_way.clear();
        }
        self.forget_keys();
        self.front.messages.drop_seen();
    }

    /// After a no, the message line says what to do.
    pub(super) fn ask_to_replace(&mut self, running: &Running) {
        let works = self.works_at_stop(running);
        let question = Question::replace(&self.engine_version, running, works);
        self.front.ask_later(question);
    }

    /// For the key: asks first if that could end something.
    pub(super) fn on_restart_key(&mut self) -> Vec<Effect> {
        let running = self.sessions_to_lose();
        let may_end = !running.is_empty() || self.works_at_stop(&running).is_some();
        if self.front.engine == Engine::OtherVersion && may_end {
            // Once, and before what is open.
            self.front.dialogs.retain(|dialog| !dialog.is_restart());
            self.ask_to_replace(&running);
            self.front.dialogs.rotate_right(1);
            return Vec::new();
        }
        self.restart_engine()
    }

    pub(super) fn restart_engine(&mut self) -> Vec<Effect> {
        self.lose_engine(Engine::Starting);
        vec![Effect::RestartEngine]
    }

    /// `asks` is whether to ask even if nobody is working.
    pub(super) fn shut_down(&mut self, asks: bool) -> Vec<Effect> {
        let shutdown = vec![Effect::Send(ToEngine::Shutdown)];
        if !matches!(self.front.engine, Engine::Connected | Engine::OtherVersion) {
            return self.dispatch(shutdown);
        }
        let running = self.sessions_to_lose();
        if asks || !running.is_empty() || self.works_at_stop(&running).is_some() {
            self.ask_for_shutdown();
            return Vec::new();
        }
        shutdown
    }

    pub(super) fn ask_for_shutdown(&mut self) {
        let running = self.sessions_to_lose();
        let works = self.works_at_stop(&running);
        let question = Question::shutdown(running, works);
        self.front.ask_later(question);
    }

    /// Whether the key for a restart of the engine works.
    pub(super) fn can_restart(&self) -> bool {
        matches!(
            self.front.engine,
            Engine::Stopped | Engine::BrokeOff | Engine::Late | Engine::OtherVersion
        )
    }

    /// `first` is what to press before the key.
    pub(super) fn late(&self, first: &str) -> String {
        let key = self.way_to_restart();
        format!("The engine wasn't ready in time. Press {first}{key} to try again.")
    }

    pub(super) fn other_version(&self) -> String {
        let key = self.way_to_restart();
        format!("The engine is another version. Restart it with {key}, or quit with :qa.")
    }

    /// What becomes of agents that work by themselves. `running` is what the user reads
    /// before that.
    fn works_at_stop(&self, running: &Running) -> Option<String> {
        let snapshot = self.snapshot.as_ref().filter(|_| self.busy.is_none());
        // Those of a demo are made up.
        if self.demo || snapshot.is_some_and(|snapshot| snapshot.works.is_some()) {
            return snapshot.and_then(Snapshot::works_at_stop);
        }
        let too = if running.is_empty() { "" } else { " too" };
        Some(format!(
            "Agents that work by themselves may be interrupted{too}. They go on after the next \
             start."
        ))
    }

    /// What the end of the engine would end.
    pub(super) fn sessions_to_lose(&self) -> Running {
        match (self.busy, &self.snapshot) {
            (Some(busy), _) => Running::Count(busy),
            (None, Some(snapshot)) => Running::Names(snapshot.sessions_to_lose()),
            (None, None) => Running::Count(0),
        }
    }
}
