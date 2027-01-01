//! What every part of the window needs to speak with the user and with the engine, and what it
//! may see of the rest.

use std::collections::VecDeque;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::Note;
use super::dialogs::Dialog;
use super::engine::Engine;
use super::messages::Messages;
use crate::domain::{JiraAccount, Snapshot, StoryService};

pub(super) struct Front {
    pub messages: Messages,
    /// The first one is open.
    pub dialogs: VecDeque<Dialog>,
    pub note: Option<Note>,
    pub engine: Engine,
    /// The number of the last question about a story or something on GitHub.
    pub last_ask: u64,
    /// The number of the last order, such as a change in Jira.
    pub last_id: u64,
}

impl Default for Front {
    fn default() -> Self {
        Self {
            messages: Messages::default(),
            dialogs: VecDeque::new(),
            note: None,
            engine: Engine::Connected,
            last_ask: 0,
            last_id: 0,
        }
    }
}

impl Front {
    /// Whether the engine is there. If not, the user hears why nothing happens.
    pub fn finds_engine(&mut self) -> bool {
        let is_there = self.engine == Engine::Connected;
        if !is_there {
            self.note = Some(Note::NoEngine);
        }
        is_there
    }

    /// The number for a new question to the engine. Its answer comes with the same one.
    pub fn next_ask(&mut self) -> u64 {
        self.last_ask += 1;
        self.last_ask
    }

    /// The number for a new order to the engine. Its outcome comes with the same one.
    pub fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    /// Tells the user to wait for something that only the engine can bring. Without one,
    /// they hear that instead.
    pub fn ask_to_wait(&mut self, text: &str) {
        if self.finds_engine() {
            self.messages.inform(text);
        }
    }

    /// Asks something that comes by itself. The user can be doing something else by then, so
    /// it waits behind all that is open. Otherwise it would take a key that was meant for that.
    pub fn ask_later(&mut self, question: impl Into<Dialog>) {
        self.dialogs.push_back(question.into());
    }

    /// The same for a question about what is open. That waited for the answer and took no
    /// text meanwhile, so the question comes before it. If it is closed by now, the question
    /// waits like any other.
    pub fn ask_before(&mut self, question: impl Into<Dialog>, is_its: impl Fn(&Dialog) -> bool) {
        match self.dialogs.iter().position(is_its) {
            Some(place) => self.dialogs.insert(place, question.into()),
            None => self.ask_later(question),
        }
    }
}

/// What a part of the window works with. It can't reach any other part, so whoever reads one
/// of them needs to know only this.
pub(super) struct Around<'a> {
    pub front: &'a mut Front,
    pub snapshot: Option<&'a Snapshot>,
    pub time_zone: &'a TimeZone,
    /// When the last frame was drawn.
    pub drawn_at: Timestamp,
}

/// [`Around`] for a part of `App`, as in `self.sprints.on_step(step, &mut around!(self))`. It is a
/// macro, because a function would borrow the part too. A part that needs only [`Front`] gets
/// `&mut self.front`.
macro_rules! around {
    ($app:expr) => {
        $crate::ui::app::front::Around {
            front: &mut $app.front,
            snapshot: $app.snapshot.as_ref(),
            time_zone: &$app.time_zone,
            drawn_at: $app.drawn_at.get(),
        }
    };
}
pub(super) use around;

impl Around<'_> {
    pub fn account(&self) -> Option<JiraAccount> {
        self.snapshot?.account.clone()
    }

    /// Where the stories are, as far as it is known.
    pub fn service(&self) -> StoryService {
        self.snapshot.map(|s| s.service).unwrap_or_default()
    }

    /// One of our own texts about Jira, for the service that has the stories.
    pub fn says(&self, text: &'static str) -> String {
        self.service().says(text)
    }
}
