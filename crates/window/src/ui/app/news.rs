//! What the engine tells: an agent, a colleague or a pipeline calls the user. And the way
//! there.

use std::cell::Cell;
use std::collections::VecDeque;

use jiff::{SignedDuration, Timestamp};

use super::App;
use super::dialogs::Dialog;
use crate::domain::{Caller, Cause, ItemRef, JiraAccount, PrId, Reason, still_calls};
use crate::ui::command::{Cmd, ScreenId};
use crate::ui::hits::Target;
use crate::ui::layout::PaneId;
use crate::ui::screens::detail::{Detail, Tab};
use crate::ui::text::clean;

/// More than so many become one message, so that nobody has to press a key for each after a
/// break.
const MOST: usize = 3;
/// So long, a message stays whatever the user presses. It can come while they type.
const STAYS: SignedDuration = SignedDuration::from_secs(3);
const NO_NEWS: &str = "There is no news to open.";
const AGENT_GONE: &str = "This agent isn't in the lists any more.";
const PR_GONE: &str = "This pull request isn't in the lists any more.";

/// What is still to be shown, one after the other.
#[derive(Default)]
pub(super) struct News {
    waits: VecDeque<One>,
    /// When the first one was drawn.
    shown_at: Cell<Option<Timestamp>>,
    /// What the last message was about that the user could see, or has opened.
    last: Option<About>,
    /// What was on the screen when the user pressed the first key of a sequence.
    meant: Option<About>,
    /// When the user left a program, which the message asks for before its keys.
    left_at: Option<Timestamp>,
}

/// `None` stands for more than one, which are in the first list.
type About = Option<Cause>;

pub(super) struct One {
    pub text: String,
    about: About,
    pub offer: Target,
}

impl News {
    /// An agent calls for one reason at a time, so its older one is gone by now. A pull request
    /// can call for several at once.
    fn add(&mut self, text: String, about: About) {
        let offer = Target::News(about.clone());
        let new = One { text, about, offer };
        let same = self.waits.iter().position(|old| old.about == new.about);
        match same {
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

    /// What the message on the screen is about.
    fn on_screen(&self) -> Option<&About> {
        let first = self.waits.front().filter(|_| self.shown_at.get().is_some());
        first.map(|one| &one.about)
    }

    /// The user has left a program, maybe on their way to what the message is about.
    pub fn leave_program(&mut self, now: Timestamp) {
        self.left_at = Some(now);
    }

    /// The user pressed or clicked something. `goes_on` is for the later keys of a sequence or
    /// of a search in the menu. By then the next message can be there, but they mean the one
    /// that they saw when they began.
    pub fn on_input(&mut self, goes_on: bool, now: Timestamp) {
        let has_just_left = self.left_at.take().is_some_and(|at| is_soon(at, now));
        if goes_on || has_just_left {
            return;
        }
        self.meant = self.on_screen().cloned();
        let Some(at) = self.shown_at.get() else {
            return;
        };
        self.last.clone_from(&self.meant);
        if !is_soon(at, now) {
            self.waits.pop_front();
            self.shown_at.set(None);
        }
    }

    /// What the last message was about, also if it is gone.
    fn to_open(&self) -> Option<About> {
        let first = self.waits.front().map(|one| &one.about);
        let seen = self.meant.as_ref().or(self.on_screen());
        seen.or(self.last.as_ref()).or(first).cloned()
    }

    /// The user goes there, or is there already. So it is no news any more.
    fn drop_about(&mut self, about: &About) {
        self.keep(|other| other != about);
    }

    /// The user opens it, which is also possible if it came after the first of the keys.
    fn open(&mut self, about: &About) {
        self.last = Some(about.clone());
        self.drop_about(about);
    }

    /// Drops those that aren't true any more.
    fn keep_true(&mut self, is_true: impl Fn(&About) -> bool) {
        // The user has read it, and may press its keys in this moment.
        if let Some(gone) = self.on_screen().filter(|about| !is_true(about)) {
            self.last = Some(gone.clone());
        }
        self.keep(is_true);
    }

    fn keep(&mut self, is_wanted: impl Fn(&About) -> bool) {
        if self.waits.front().is_some_and(|one| !is_wanted(&one.about)) {
            self.shown_at.set(None);
        }
        self.waits.retain(|one| is_wanted(&one.about));
    }
}

/// Whether so little time has passed that the user can still be reading. The clock may have
/// gone back.
pub(super) fn is_soon(since: Timestamp, now: Timestamp) -> bool {
    (SignedDuration::ZERO..STAYS).contains(&now.duration_since(since))
}

/// Where a pull request shows what it calls for.
fn tab_of(why: Reason) -> Option<Tab> {
    match why {
        Reason::YourReview => Some(Tab::Changes),
        Reason::Changes | Reason::Approved | Reason::Comment => Some(Tab::Review),
        Reason::Pipeline => Some(Tab::Checks),
        Reason::Asks
        | Reason::Turn
        | Reason::Limit
        | Reason::LimitOver
        | Reason::Failed
        | Reason::Stalled
        | Reason::Finished => None,
    }
}

impl App {
    pub(super) fn on_news(&mut self, text: &str, account: Option<&JiraAccount>, about: About) {
        // A window that is behind hears of it late.
        let snapshot = self.snapshot.as_ref();
        let is_so = snapshot.is_some_and(|s| {
            s.account.as_ref() == account && !s.is_muted() && still_calls(s)(about.as_ref())
        });
        if !is_so || about.as_ref().is_some_and(|cause| self.is_in_view(cause)) {
            return;
        }
        if let Some(Caller::Session(id)) = about.as_ref().map(|cause| &cause.from) {
            // It may have said the same in its own words.
            self.front.messages.drop_words_of(&self.panes.name_of(*id));
        }
        let news = &mut self.front.messages.engine;
        news.add(clean(text), about);
        if news.waits.len() > MOST {
            news.waits.clear();
            news.is_covered();
            news.add(format!("More than {MOST} things need you"), None);
        }
    }

    /// After a snapshot: what the user or somebody else has settled is no news any more, and
    /// whoever mutes wants to hear of nothing.
    pub(super) fn follow_news(&mut self) {
        let news = &mut self.front.messages.engine;
        if let Some(snapshot) = self.snapshot.as_ref().filter(|_| !news.waits.is_empty()) {
            let still = still_calls(snapshot);
            news.keep_true(|about| !snapshot.is_muted() && still(about.as_ref()));
        }
    }

    /// The user may have gone there by themselves.
    pub(super) fn drop_seen_news(&mut self) {
        let waits = self.front.messages.engine.waits.iter();
        let waits = waits.filter_map(|one| one.about.as_ref());
        let seen: Vec<Cause> = waits
            .filter(|cause| self.is_in_view(cause))
            .cloned()
            .collect();
        for cause in seen {
            self.front.messages.engine.drop_about(&Some(cause));
        }
    }

    /// Whether the next key can be one of those that open the news, but not the first.
    pub(super) fn is_on_way_to_news(&self) -> bool {
        !self.pending.is_empty() || matches!(self.dialog(), Some(Dialog::All(_)))
    }

    /// The message with what to press, as long as these keys lead there.
    pub(super) fn with_way(&self, text: &str, about: &About) -> String {
        let what = if about.is_some() {
            "open it"
        } else {
            "see them"
        };
        let keys = self.keys_for(Cmd::OpenNews);
        // A form or a question takes all keys and clicks.
        let Some(keys) = keys.filter(|_| self.front.dialogs.is_empty()) else {
            return format!("{text}.");
        };
        let first = if self.is_typing() {
            format!("{} and then ", self.panes.way_out.shown())
        } else {
            String::new()
        };
        format!("{text}. Press {first}{keys} to {what}.")
    }

    /// Whether the user has it before them already.
    fn is_in_view(&self, cause: &Cause) -> bool {
        if self.panes.is_away || self.is_covered() {
            return false;
        }
        match &cause.from {
            Caller::Session(id) => self.panes.in_view().iter().any(|(other, _)| other == id),
            Caller::Work(_) | Caller::Pr(_) => {
                let there = self.page_of(cause).map(|page| place(&page));
                let pages = self.pages_in_view();
                there.is_some() && pages.iter().any(|(_, page)| Some(place(page)) == there)
            }
            Caller::DefaultBranch(_) => {
                let page = self.pages.get(self.open);
                self.detail.is_none() && page.is_some_and(|page| page.id == ScreenId::Pipelines)
            }
        }
    }

    /// Where to read about it. `None` if it is gone, or if it has no page.
    fn page_of(&self, cause: &Cause) -> Option<Detail> {
        let snapshot = self.snapshot.as_ref()?;
        let (item, pr) = match &cause.from {
            Caller::Work(id) => (ItemRef::Work(*id), None),
            Caller::Pr(id) => (ItemRef::Pr(id.clone()), Some(id.clone())),
            Caller::Session(_) | Caller::DefaultBranch(_) => return None,
        };
        let mut page = Detail::open(&item, snapshot).ok()?;
        if let Some(tab) = tab_of(cause.why) {
            page.turn_to(tab, pr, snapshot);
        }
        Some(page)
    }

    /// The open stories and pull requests, each with its pane if there are panes.
    fn pages_in_view(&self) -> Vec<(Option<PaneId>, &Detail)> {
        if !self.panes.is_shown {
            return self.detail.iter().map(|page| (None, page)).collect();
        }
        let panes = self.panes.visible().into_iter();
        let pages = panes.filter_map(|pane| Some((Some(pane), self.story_in(pane)?)));
        pages.collect()
    }

    pub(super) fn has_news_to_open(&self) -> bool {
        self.front.messages.engine.to_open().is_some()
    }

    /// Opens what the last message is about.
    pub(super) fn open_last_news(&mut self) {
        match self.front.messages.engine.to_open() {
            Some(about) => self.open_news(&about),
            None => self.front.messages.inform(NO_NEWS),
        }
    }

    pub(super) fn open_news(&mut self, about: &About) {
        self.front.messages.engine.open(about);
        let Some(cause) = about else {
            return self.show(ScreenId::Work);
        };
        match &cause.from {
            Caller::DefaultBranch(_) => self.show(ScreenId::Pipelines),
            Caller::Session(id) if self.agent(*id).is_none() => {
                self.front.messages.inform(AGENT_GONE);
            }
            Caller::Session(id) => {
                let mut panes = self.panes.visible().into_iter();
                match panes.find(|pane| self.panes.session_in(*pane) == Some(*id)) {
                    Some(pane) => self.go_to_news_in(pane),
                    None => self.open_pane(*id, false),
                }
            }
            Caller::Work(_) | Caller::Pr(_) => match self.page_of(cause) {
                Some(page) => self.open_page_of_news(&page),
                None if cause.from.is_agent() => self.front.messages.inform(AGENT_GONE),
                None => self.front.messages.inform(PR_GONE),
            },
        }
    }

    /// Goes to where the story is open already, or opens it.
    fn open_page_of_news(&mut self, page: &Detail) {
        let (item, tab, pr) = page.place();
        let pages = self.pages_in_view();
        let open = pages.iter().find(|(_, open)| open.is_about(&item));
        match open.map(|(pane, _)| *pane) {
            Some(Some(pane)) => self.go_to_news_in(pane),
            Some(None) => self.uncover(),
            None => self.open_made(&item),
        }
        let detail = self.detail.as_mut().filter(|open| open.is_about(&item));
        if let Some((detail, snapshot)) = detail.zip(self.snapshot.as_ref()) {
            detail.turn_to(tab, pr, snapshot);
        }
    }

    fn go_to_news_in(&mut self, pane: PaneId) {
        self.uncover();
        self.follow_story();
        self.arrange(self.panes.tabs.focus_on(pane));
    }
}

/// The other pull requests of a story don't matter where none is shown.
fn place(page: &Detail) -> (ItemRef, Tab, Option<PrId>) {
    let (item, tab, pr) = page.place();
    (item, tab, pr.filter(|_| tab.is_for_pr()))
}
