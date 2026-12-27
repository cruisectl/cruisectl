//! What the engine tells: an agent, a colleague or a pipeline calls the user. And the way
//! there.

use std::cell::Cell;
use std::collections::VecDeque;

use jiff::{SignedDuration, Timestamp};

use super::App;
use crate::domain::{Caller, ItemRef, Snapshot};
use crate::ui::command::{Cmd, ScreenId};
use crate::ui::hits::Target;
use crate::ui::screens::detail::Detail;
use crate::ui::text::clean;

/// More than so many become one message, so that nobody has to press a key for each after a
/// break.
const MOST: usize = 3;
/// So long, a message stays whatever the user presses. It can come while they type.
const STAYS: SignedDuration = SignedDuration::from_secs(3);
const NO_NEWS: &str = "There is no news to open.";
const IS_GONE: &str = "This agent isn't in the lists any more.";

/// What is still to be shown, one after the other.
#[derive(Default)]
pub(super) struct News {
    waits: VecDeque<One>,
    /// When the first one was drawn.
    shown_at: Cell<Option<Timestamp>>,
    /// What the last message was about that the user could see when they pressed a key.
    last: Option<About>,
    /// Where the user went last.
    opened: Option<About>,
}

/// `None` stands for more than one, which are in the first list.
type About = Option<Caller>;

pub(super) struct One {
    pub text: String,
    about: About,
    pub offer: Target,
}

impl News {
    fn add(&mut self, text: String, about: About) {
        let offer = Target::News(about.clone());
        let new = One { text, about, offer };
        let same = self.waits.iter().position(|one| one.about == new.about);
        match same {
            // The older one isn't true any more.
            Some(at) => self.waits[at] = new,
            None => self.waits.push_back(new),
        }
        if same == Some(0) {
            self.shown_at.set(None);
        }
    }

    /// The one to draw now, and how many wait behind it.
    pub fn show(&self, now: Timestamp) -> Option<(&One, usize)> {
        let first = self.waits.front()?;
        if self.shown_at.get().is_none() {
            self.shown_at.set(Some(now));
        }
        Some((first, self.waits.len() - 1))
    }

    /// Something else covers it. Its time begins once nothing does.
    pub fn is_covered(&self) {
        self.shown_at.set(None);
    }

    /// The user pressed or clicked something. `goes_on` is for the later keys of a sequence, a
    /// command or a search in the menu. By then the next message can be there, but they mean
    /// the one that they saw when they began.
    pub fn on_input(&mut self, goes_on: bool, now: Timestamp) {
        let Some(at) = self.shown_at.get().filter(|_| !goes_on) else {
            return;
        };
        self.last = self.waits.front().map(|one| one.about.clone());
        // The clock may have gone back.
        if !(SignedDuration::ZERO..STAYS).contains(&now.duration_since(at)) {
            self.waits.pop_front();
            self.shown_at.set(None);
        }
    }

    /// What the last message was about, also if it is gone. If the user was there already, it
    /// is the first one that waits, or else the same again.
    fn to_open(&self) -> Option<About> {
        let first = || self.waits.front().map(|one| one.about.clone());
        let last = self.last.clone().or_else(first);
        last.or_else(|| self.opened.clone())
    }

    /// The user goes there, so it is no news any more.
    fn drop_about(&mut self, about: &About) {
        self.last = None;
        self.opened = Some(about.clone());
        let is_first = self.waits.front().is_some_and(|one| one.about == *about);
        self.waits.retain(|one| one.about != *about);
        if is_first {
            self.shown_at.set(None);
        }
    }
}

impl App {
    pub(super) fn on_news(&mut self, text: &str, about: About) {
        if about.as_ref().is_some_and(|caller| self.is_in_view(caller)) {
            return;
        }
        if let Some(Caller::Session(id)) = about {
            // It may have said the same in its own words.
            self.messages.drop_words_of(&self.name_of(id));
        }
        self.messages.engine.add(self.with_way(text, &about), about);
        if self.messages.engine.waits.len() > MOST {
            let text = self.with_way(&format!("More than {MOST} things need you"), &None);
            self.messages.engine.waits.clear();
            self.messages.engine.is_covered();
            self.messages.engine.add(text, None);
        }
    }

    fn with_way(&self, text: &str, about: &About) -> String {
        let text = clean(text);
        let what = if about.is_some() {
            "open it"
        } else {
            "see them"
        };
        match self.keys_for(Cmd::OpenNews) {
            Some(keys) => format!("{text}. Press {keys} to {what}."),
            None => format!("{text}."),
        }
    }

    /// Whether the user has it before them already.
    fn is_in_view(&self, caller: &Caller) -> bool {
        if self.panes.is_away || self.help.is_some() {
            return false;
        }
        match caller {
            Caller::Session(id) => self.panes.in_view().iter().any(|(other, _)| other == id),
            Caller::Work(id) => self.has_open(&ItemRef::Work(*id)),
            Caller::Pr(id) => self.has_open(&ItemRef::Pr(id.clone())),
            Caller::DefaultBranch(_) => {
                let page = self.pages.get(self.open);
                self.detail.is_none() && page.is_some_and(|page| page.id == ScreenId::Pipelines)
            }
        }
    }

    /// Whether exactly that is open which the way there would open. Another tab of the same
    /// story doesn't show it.
    fn has_open(&self, item: &ItemRef) -> bool {
        let there = |s: &Snapshot| Detail::open(item, s).ok().map(|detail| detail.place());
        let there = self.snapshot.as_ref().and_then(there);
        there.is_some() && self.detail.as_ref().map(Detail::place) == there
    }

    pub(super) fn has_news_to_open(&self) -> bool {
        self.messages.engine.to_open().is_some()
    }

    /// Opens what the last message is about.
    pub(super) fn open_last_news(&mut self) {
        match self.messages.engine.to_open() {
            Some(about) => self.open_news(&about),
            None => self.messages.inform(NO_NEWS),
        }
    }

    pub(super) fn open_news(&mut self, about: &About) {
        self.messages.engine.drop_about(about);
        match about {
            None => self.show(ScreenId::Work),
            Some(Caller::DefaultBranch(_)) => self.show(ScreenId::Pipelines),
            Some(Caller::Session(id)) if self.agent(*id).is_none() => {
                self.messages.inform(IS_GONE);
            }
            Some(Caller::Session(id)) => self.open_pane(*id, false),
            Some(Caller::Work(id)) => self.open_made(&ItemRef::Work(*id)),
            Some(Caller::Pr(id)) => self.open_made(&ItemRef::Pr(id.clone())),
        }
    }
}
