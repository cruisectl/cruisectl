//! The connection to the engine: its loss, a restart and its end.

use super::questions::{Question, Running};
use super::{App, Effect, Note};
use crate::domain::Snapshot;
use crate::protocol::{PROTOCOL, ToEngine};
use crate::ui::screens::detail::Detail;
use crate::ui::text::clean;

const UNKNOWN_RESULT: &str = "The result of a change is unknown. The next sync will show it.";
const UNKNOWN_DEED: &str = "Nobody knows yet whether this worked. Look at it on GitHub before you \
    send it again.";
/// An engine with another protocol can't say whether there are any.
const UNSEEN_WORKS: &str = "Agents that work by themselves may be interrupted too. They go on \
    after the next start.";
const AFRESH: &str = "The demo started afresh, so your changes are gone.";

/// The connection to the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Engine {
    Connected,
    Stopped,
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
    /// As soon as nothing runs in it.
    Later {
        is_told: bool,
    },
}

impl App {
    /// The engine is gone.
    /// During a restart it only means the old engine, so it is ignored then.
    pub fn on_disconnect(&mut self) {
        if self.engine != Engine::Starting {
            self.lose_engine(Engine::Stopped);
        }
    }

    /// The restart led to a new engine, not back to one that was running.
    pub fn on_new_engine(&mut self) {
        self.on_started_engine();
        if self.demo {
            self.messages.inform(AFRESH);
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
            Some(text) if !self.messages.has_news() => {
                self.works_news = WorksNews::Known;
                self.messages.inform(&text);
            }
            Some(_) => {}
        }
    }

    /// The engine could not be restarted; `why` is for the user.
    pub fn on_failed_restart(&mut self, why: &str) {
        self.lose_engine(Engine::Stopped);
        self.messages.fail(why);
    }

    /// A new engine isn't ready yet, but goes on starting.
    pub fn on_late_engine(&mut self) {
        self.lose_engine(Engine::Late);
        // The next try finds it running, as if it had been there before.
        self.on_started_engine();
    }

    pub(super) fn on_welcome(&mut self, protocol: u32, version: &str, busy: usize) {
        self.engine = if protocol == PROTOCOL {
            Engine::Connected
        } else {
            Engine::OtherVersion
        };
        self.find_engine();
        self.find_engine_for_post();
        self.undo = None;
        self.on_screen = None;
        self.busy = Some(busy);
        self.engine_version = version.into();
        self.note = self.note.filter(|note| *note != Note::NoEngine);
        self.offer = RestartOffer::Nothing;
        // That was about the engine before.
        self.dialogs.retain(|dialog| !dialog.is_restart());
        if protocol != PROTOCOL {
            self.ask_to_replace(Running::Count(busy));
        } else if version != env!("CARGO_PKG_VERSION") {
            self.offer = RestartOffer::Later { is_told: false };
        }
    }

    /// Whether surely nothing would be interrupted by a restart.
    pub(super) fn is_idle(&self) -> bool {
        self.is_busy() == Some(false)
    }

    fn is_busy(&self) -> Option<bool> {
        // The data can be of the engine before until this one has sent its own.
        let snapshot = self.snapshot.as_ref().filter(|_| self.busy.is_none());
        snapshot.and_then(Snapshot::is_busy)
    }

    /// Asks for the restart once nothing runs in the engine, and says so before.
    pub(super) fn offer_when_idle(&mut self) {
        let RestartOffer::Later { is_told } = self.offer else {
            return;
        };
        match self.is_busy() {
            Some(false) => {
                self.offer = RestartOffer::Nothing;
                self.messages.go_on(&self.later(), "");
                let question = Question::restart(&self.engine_version);
                self.dialogs.push_back(question.into());
            }
            Some(true) if !is_told && !self.messages.has_news() => self.offer_later(),
            _ => {}
        }
    }

    pub(super) fn offer_later(&mut self) {
        self.offer = RestartOffer::Later { is_told: true };
        self.messages.inform(&self.later());
    }

    fn later(&self) -> String {
        let engine = clean(&self.engine_version);
        format!("The engine is still version {engine}. The restart is offered once nothing runs.")
    }

    /// Whatever was asked is lost with the connection, and nobody will say what
    /// became of the changes on their way.
    fn lose_engine(&mut self, engine: Engine) {
        self.engine = engine;
        self.lose_story_answers();
        self.lose_post_answers();
        self.lose_sprint_answers();
        self.lose_agent_answers();
        self.opening = None;
        if self.deeds.iter().any(|asked| asked.is_agreed) {
            self.messages.fail(UNKNOWN_DEED);
        }
        match self.sent.len() {
            0 => {}
            1 => self.messages.fail(UNKNOWN_RESULT),
            many => self.messages.fail(&format!(
                "The results of {many} changes are unknown. The next sync will show them."
            )),
        }
        self.sent.clear();
        self.lose_works();
        self.lose_deeds();
        self.undo = None;
        self.lose_panes();
        let details = self.way.iter_mut().chain(&mut self.detail);
        details.for_each(Detail::forget_questions);
        for shelved in self.panes.stories.values_mut() {
            let details = shelved.way.iter_mut().chain([&mut shelved.detail]);
            details.for_each(Detail::forget_questions);
        }
        self.looks.forget_question();
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.pending.clear();
            snapshot.putting_back.clear();
            snapshot.under_way.clear();
        }
        self.forget_keys();
        self.messages.drop_seen();
    }

    /// After a no, the message line says what to do.
    pub(super) fn ask_to_replace(&mut self, running: Running) {
        let question = Question::replace(&self.engine_version, running, self.unseen_works());
        self.dialogs.push_back(question.into());
    }

    /// The agents of a demo are made up.
    fn unseen_works(&self) -> Option<&'static str> {
        (self.engine == Engine::OtherVersion && !self.demo).then_some(UNSEEN_WORKS)
    }

    /// For the key: asks first if that could end something.
    pub(super) fn on_restart_key(&mut self) -> Vec<Effect> {
        let running = self.sessions_to_lose();
        let may_end = !running.is_empty() || self.unseen_works().is_some();
        if self.engine == Engine::OtherVersion && may_end {
            // Once, and before what is open.
            self.dialogs.retain(|dialog| !dialog.is_restart());
            self.ask_to_replace(running);
            self.dialogs.rotate_right(1);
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
        if !matches!(self.engine, Engine::Connected | Engine::OtherVersion) {
            return self.dispatch(shutdown);
        }
        if asks || !self.sessions_to_lose().is_empty() || self.works_at_stop().is_some() {
            self.ask_for_shutdown();
            return Vec::new();
        }
        shutdown
    }

    pub(super) fn ask_for_shutdown(&mut self) {
        let question = Question::shutdown(self.sessions_to_lose(), self.works_at_stop());
        self.dialogs.push_back(question.into());
    }

    /// Tells the user to wait for something that only the engine can bring. Without one,
    /// they hear that instead.
    pub(super) fn ask_to_wait(&mut self, text: &str) {
        if self.engine == Engine::Connected {
            self.messages.inform(text);
        } else {
            self.note = Some(Note::NoEngine);
        }
    }

    /// Whether the key for a restart of the engine works.
    pub(super) fn can_restart(&self) -> bool {
        matches!(
            self.engine,
            Engine::Stopped | Engine::Late | Engine::OtherVersion
        )
    }

    /// `first` is what to press before the key.
    pub(super) fn late(&self, first: &str) -> String {
        let key = self.restart_key();
        format!("The engine wasn't ready in time. Press {first}{key} to try again.")
    }

    pub(super) fn other_version(&self) -> String {
        let key = self.restart_key();
        format!("The engine is another version. Restart it with {key}, or quit with :q.")
    }

    fn works_at_stop(&self) -> Option<String> {
        let snapshot = self.snapshot.as_ref().filter(|_| self.busy.is_none());
        let works = snapshot.and_then(Snapshot::works_at_stop);
        works.or_else(|| self.unseen_works().map(Into::into))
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
