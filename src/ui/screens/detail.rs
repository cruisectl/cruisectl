//! Everything about one story, pull request or run, in tabs.
//!
//! The app lays it over the screen that named the item. It follows the item by
//! its ID, so new data changes neither the tab nor the place in the text.

pub(super) mod agent;
mod answers;
mod cause;
mod changes;
mod checks;
mod diff;
pub(super) mod doc;
mod facts;
pub(super) mod flow;
mod folder;
pub(super) mod frame;
mod half_merge;
mod hints;
mod look;
mod mouse;
mod need_round;
mod notes;
mod overview;
mod own_review;
pub(super) mod pager;
mod past;
mod picking;
mod prepared;
pub(super) mod proofs;
mod readiness;
mod reading;
mod review;
mod rich;
mod said;
pub(super) mod search;
pub(in crate::ui) mod shorten;
mod since;
pub(in crate::ui) mod split;
mod story;
mod subject;
mod tab;
mod table;
mod talk;
mod test_output;
mod to_editor;
mod trial;
mod waiting;
mod whole;
mod work;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use jiff::Timestamp;

use super::looks::Looks;
use super::queue::keys_for;
use super::words::{CLEAR_SEARCH, CLEAR_SELECTION};
use super::{View, words};
use crate::domain::folder_changes::FolderOwner;
use crate::domain::work::WorkView;
use crate::domain::{
    self, Closed, ItemRef, NotesOf, Pr, PrId, ReviewDraft, Session, Snapshot, StoryDetails,
    StoryKey, Unread,
};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::forms::answer::noted_folder;
use crate::ui::notices::{NO_SEARCH, ONLY_IN_CHANGES};
use crate::ui::text::clean;
use crate::ui::theme::Theme;
use doc::Doc;
use facts::Facts;
use folder::ChangesOf;
pub(in crate::ui) use frame::{PageEdges, PageMark, PagePlaces};
pub(in crate::ui) use need_round::NeedRound;
use pager::Pager;
use picking::Picked;
use prepared::{Basis, Prepared};
pub(in crate::ui) use reading::Reading;
use since::New;
use subject::Subject;
pub(in crate::ui) use subject::{home, pr_of_run};
use tab::first_place;

const ONLY_TAB: &str = "There is no other tab here.";
const FIRST_PR: &str = "This is the first pull request. {previous_tab} goes to the tab before.";
const LAST_PR: &str = "This is the last pull request. {next_tab} goes to the next tab.";
const FIRST_FOLDER: &str = "This is the first work folder. {previous_tab} goes to the tab before.";
const LAST_FOLDER: &str = "This is the last work folder. {next_tab} goes to the next tab.";

pub use doc::Link;
pub use tab::Tab;

/// What the texts of the tabs depend on besides the item.
#[derive(Clone, Copy)]
pub(super) struct Context {
    /// The columns for text.
    pub width: usize,
    pub now: Timestamp,
    /// Whoever waits since before this has waited too long.
    pub too_long_ago: Timestamp,
    pub theme: Theme,
}

/// What the user can do about the item now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ui) struct PageStep {
    pub key: String,
    pub cmd: Cmd,
    pub what: &'static str,
}

/// What stands alone on the tab of agents.
pub(in crate::ui) enum SoleAgent<'a> {
    Work(&'a WorkView),
    /// The newest counts, if there are several.
    Terminal,
}

/// Keys that the page shows in its text.
#[derive(Default)]
pub(in crate::ui) struct PageKeys {
    /// From one pull request to another.
    pub switch: Vec<(String, Cmd)>,
    pub steps: Vec<PageStep>,
}

pub struct Detail {
    item: ItemRef,
    tab: Tab,
    /// The pull request to show. Without one it is the first of the story.
    pr: Option<PrId>,
    /// The work folder whose changes the Changes tab shows instead of those of the pull
    /// request.
    folder: Option<FolderOwner>,
    /// The pull request that has taken the place of a work folder while that was open. The
    /// user hasn't heard of it yet.
    arrived: Option<PrId>,
    /// A place in every tab.
    pagers: [Pager; Tab::ALL.len()],
    search: String,
    /// The place before the first character of a search was typed.
    before_search: Option<Pager>,
    notice: Option<String>,
    /// How it was drawn last.
    drawn: Cell<Context>,
    /// The next steps that it showed then.
    steps: RefCell<Vec<PageStep>>,
    /// The whole story of the item, if it has one.
    reading: Option<Reading>,
    /// What the tabs show from GitHub.
    looks: Looks,
    /// Pull requests with other changes than the user last saw here.
    moved: BTreeSet<PrId>,
    picked: Picked,
    new: New,
    /// The rows for the present data.
    prepared: Prepared,
    /// That data, without the whole story.
    facts: Option<Facts>,
    /// It ends with this page, and stays with it in a pane or on another screen.
    pub(in crate::ui) need_round: Option<NeedRound>,
}

impl Detail {
    /// The error is what to tell the user.
    pub fn open(item: &ItemRef, s: &Snapshot) -> Result<Self, String> {
        let (tab, pr) = first_place(item, s);
        let mut detail = Self {
            item: home(item, s),
            tab,
            pr,
            folder: None,
            arrived: None,
            pagers: Default::default(),
            search: String::new(),
            before_search: None,
            notice: None,
            drawn: Cell::new(Context {
                width: 80,
                now: Timestamp::UNIX_EPOCH,
                too_long_ago: Timestamp::UNIX_EPOCH,
                theme: Theme::default(),
            }),
            steps: RefCell::default(),
            reading: None,
            looks: Looks::default(),
            moved: BTreeSet::new(),
            picked: Picked::default(),
            new: New::default(),
            prepared: Prepared::default(),
            facts: None,
            need_round: None,
        };
        if let ItemRef::Run(id) = item {
            detail.pagers[Tab::Checks.index()] = Pager::at_part(checks::part(*id));
        }
        detail.follow(s)?;
        Ok(detail)
    }

    /// The item and the open tab.
    pub fn scene(&self) -> (ItemRef, Tab) {
        (self.item.clone(), self.tab)
    }

    /// Whether the data still has it.
    pub fn is_there(&self, snapshot: &Snapshot) -> bool {
        Subject::find(&self.item, snapshot).is_some()
    }

    pub fn is_about(&self, item: &ItemRef) -> bool {
        self.item == *item
    }

    /// Another story opens. Nobody will take the answer to a question that is
    /// on its way, so it is asked again after the return.
    pub fn leave(&mut self) {
        if let Some(reading) = self.reading.as_mut().filter(|reading| reading.is_waiting()) {
            reading.forget_question();
        }
        self.looks.forget_question();
    }

    /// The item, the open tab and the pull request that is shown.
    pub fn place(&self) -> (ItemRef, Tab, Option<PrId>) {
        (self.item.clone(), self.tab, self.pr().cloned())
    }

    /// Finds the item in new data. The error is what to say if it is gone.
    pub fn follow(&mut self, s: &Snapshot) -> Result<(), String> {
        if let Some(subject) = Subject::find(&self.item, s) {
            let before = (self.tab, self.changes_of());
            let facts = Some(Facts::of(&subject));
            if self.facts != facts {
                let known = self.facts.iter().flat_map(Facts::works);
                let is_other = |work: &&WorkView| known.clone().all(|other| other != *work);
                // What is here about them is from before.
                let others: Vec<_> = subject.works.iter().copied().filter(is_other).collect();
                for work in others {
                    self.looks.read_again(&domain::Subject::Work(work.id));
                    self.looks.read_again(&domain::Subject::Proofs(work.id));
                }
                self.facts = facts;
                self.prepared = Prepared::default();
            }
            let tabs = subject.tabs();
            if !tabs.contains(&self.tab) {
                self.tab = *tabs.first().unwrap_or(&self.tab);
            }
            self.follow_changes(&subject);
            if before != (self.tab, self.changes_of()) {
                self.picked.end_selection();
            }
            let key = subject.story.map(|story| &story.key);
            if self.reading.as_ref().map(Reading::key) != key {
                self.reading = key.cloned().map(Reading::of);
            }
            return Ok(());
        }
        Err(format!("{} isn't there any more.", self.name()))
    }

    /// What the user calls the item.
    pub fn name(&self) -> String {
        match &self.item {
            ItemRef::Story(key) => clean(&key.0),
            ItemRef::Pr(id) => format!("#{}", id.number),
            ItemRef::Run(_) => "This run".into(),
            ItemRef::Work(_) => "This work".into(),
        }
    }

    pub(in crate::ui) fn reading(&self) -> Option<&Reading> {
        self.reading.as_ref()
    }

    pub(in crate::ui) fn reading_mut(&mut self) -> Option<&mut Reading> {
        self.reading.as_mut()
    }

    /// Takes what the engine says about a story, and says whether the page
    /// reads differently now.
    pub fn read(
        &mut self,
        ask: u64,
        key: &StoryKey,
        answer: Result<Box<StoryDetails>, Unread>,
    ) -> bool {
        let Some(reading) = &mut self.reading else {
            return false;
        };
        let problem = reading.problem().map(String::from);
        let is_new = reading.answer(ask, key, answer);
        let has_moved = reading.problem() != problem.as_deref();
        if is_new {
            self.prepared = Prepared::default();
        }
        is_new || has_moved
    }

    /// Runs any command but `Back`, `Browser` and `Undo`, which are for the app.
    pub fn on_cmd(&mut self, cmd: Cmd, s: &Snapshot) -> Vec<Effect> {
        self.before_search = None;
        let Some(subject) = Subject::find(&self.item, s) else {
            return Vec::new();
        };
        self.notice = self.answer(cmd, &subject);
        if self.notice.is_some() {
            return Vec::new();
        }
        if self.picks(cmd, &subject) {
            return self.pick(cmd, &subject);
        }
        let before = (self.tab, self.changes_of());
        match cmd {
            Cmd::Tab(number) => {
                let mut tabs = subject.tabs().into_iter();
                let wanted = tabs.find(|tab| tab.index() + 1 == usize::from(number));
                self.tab = wanted.unwrap_or(self.tab);
            }
            Cmd::NextTab => {
                let tabs = subject.tabs();
                let next = tabs.iter().find(|tab| tab.index() > self.tab.index());
                self.tab = *next.or(tabs.first()).unwrap_or(&self.tab);
            }
            Cmd::PreviousTab => {
                let tabs = subject.tabs();
                let before = tabs.iter().rfind(|tab| tab.index() < self.tab.index());
                self.tab = *before.or(tabs.last()).unwrap_or(&self.tab);
            }
            Cmd::MoveLeft | Cmd::MoveRight => {
                if let Some(other) = self.neighbor(cmd, &subject) {
                    self.go_to_changes_of(other);
                } else if let Some(tab) = self.tab_beside(cmd, &subject) {
                    self.tab = tab;
                }
            }
            Cmd::OnlyNew => self.turn_new(s),
            _ => {
                if matches!(cmd, Cmd::NextMatch | Cmd::PreviousMatch) {
                    self.unfold_all(&subject);
                }
                self.move_in_text(cmd, &subject);
            }
        }
        if before != (self.tab, self.changes_of()) {
            self.picked.end_selection();
        }
        Vec::new()
    }

    /// Goes to this tab and pull request, if they are there.
    pub fn turn_to(&mut self, tab: Tab, pr: Option<PrId>, s: &Snapshot) {
        let Some(subject) = Subject::find(&self.item, s) else {
            return;
        };
        let before = (self.tab, self.changes_of());
        if subject.tabs().contains(&tab) {
            self.tab = tab;
        }
        let is_there = |id: &PrId| subject.prs.iter().any(|pr| pr.id == *id);
        if let Some(id) = pr.filter(|id| Some(id) != self.pr() && is_there(id)) {
            self.go_to_pr(id);
        }
        if before != (self.tab, self.changes_of()) {
            self.picked.end_selection();
        }
    }

    /// The places in the text were in the other one.
    fn go_to_pr(&mut self, id: PrId) {
        self.pr = Some(id);
        self.folder = None;
        let tabs = Tab::ALL.into_iter().filter(|tab| tab.is_for_pr());
        tabs.for_each(|tab| self.pagers[tab.index()] = Pager::default());
    }

    /// Whether a key for moving around does something here.
    pub fn has_use(&self, cmd: Cmd, s: &Snapshot) -> bool {
        let subject = Subject::find(&self.item, s);
        subject.is_some_and(|subject| self.answer(cmd, &subject).is_none())
    }

    /// What to say about a key that has no use here.
    fn answer(&self, cmd: Cmd, subject: &Subject) -> Option<String> {
        let tabs = subject.tabs();
        let has_tab = |number: u8| {
            tabs.iter()
                .any(|tab| tab.index() + 1 == usize::from(number))
        };
        if self.picks(cmd, subject) {
            return None;
        }
        let text = match cmd {
            Cmd::Tab(number) if has_tab(number) => return None,
            Cmd::NextTab | Cmd::PreviousTab if tabs.len() > 1 => return None,
            Cmd::Tab(_) => "There is no such tab here.",
            Cmd::NextTab | Cmd::PreviousTab => ONLY_TAB,
            Cmd::NextChange | Cmd::PreviousChange if self.tab == Tab::Changes => return None,
            Cmd::NextChange | Cmd::PreviousChange => ONLY_IN_CHANGES,
            Cmd::OnlyNew => return self.why_nothing_new(subject.snapshot).map(Into::into),
            Cmd::SelectLines | Cmd::Copy => self.why_not_picked(),
            Cmd::NextMatch | Cmd::PreviousMatch if !self.search.is_empty() => return None,
            Cmd::NextMatch | Cmd::PreviousMatch => NO_SEARCH,
            Cmd::MoveLeft | Cmd::MoveRight if self.neighbor(cmd, subject).is_some() => return None,
            Cmd::MoveLeft | Cmd::MoveRight if self.has_several(subject) => self.at_the_end(cmd),
            Cmd::MoveLeft | Cmd::MoveRight if self.tab_beside(cmd, subject).is_some() => {
                return None;
            }
            // The text knows whether there is more of it.
            Cmd::ScrollDown | Cmd::ScrollUp | Cmd::Center => return None,
            Cmd::MoveLeft | Cmd::MoveRight if tabs.len() < 2 => ONLY_TAB,
            Cmd::MoveLeft => "This is the first tab.",
            Cmd::MoveRight => "This is the last tab.",
            _ => return words::notice(cmd, false),
        };
        Some(text.into())
    }

    fn move_in_text(&mut self, cmd: Cmd, subject: &Subject) {
        let doc = self.doc(subject);
        let pager = &mut self.pagers[self.tab.index()];
        let at = pager.index(&doc);
        let changes = || (0..doc.rows.len()).filter(|row| doc.rows[*row].starts_change);
        let matches = || search::starts(&self.prepared.matches(&doc, &self.search));
        let target = match cmd {
            Cmd::NextChange => changes().find(|row| *row > at),
            Cmd::PreviousChange => changes().rfind(|row| *row < at),
            // A search starts again at the other end.
            Cmd::NextMatch => {
                let rows = matches();
                rows.iter().find(|row| **row > at).or(rows.first()).copied()
            }
            Cmd::PreviousMatch => {
                let rows = matches();
                rows.iter().rfind(|row| **row < at).or(rows.last()).copied()
            }
            _ if pager.has_nothing_for(cmd, &doc) => {
                self.notice = words::notice(cmd, false);
                return;
            }
            _ => return pager.on_cmd(cmd, &doc),
        };
        match target {
            Some(row) => pager.jump(&doc, row),
            None if matches!(cmd, Cmd::NextMatch | Cmd::PreviousMatch) => {
                self.notice = Some(words::NOTHING_MATCHES.into());
            }
            None => {}
        }
    }

    /// A new search begins at the present place.
    pub fn begin_search(&mut self) {
        self.before_search = None;
    }

    /// Ends the selection, or else a kept search, and stays where it led to.
    /// `false` if none is on.
    pub fn end_search(&mut self) -> bool {
        self.before_search = None;
        if self.picked.end_selection() {
            return true;
        }
        !std::mem::take(&mut self.search).is_empty()
    }

    /// What `Back` does as long as [`Self::end_search`] has something to end.
    pub fn name_of_back(&self) -> Option<&'static str> {
        if self.picked.has_selection() {
            return Some(CLEAR_SELECTION);
        }
        (!self.search.is_empty()).then_some(CLEAR_SEARCH)
    }

    /// Goes to the first match from where the search began. An empty text ends
    /// the search and goes back there.
    pub fn set_search(&mut self, text: &str, s: &Snapshot) {
        let index = self.tab.index();
        let before = self.before_search.get_or_insert(self.pagers[index].clone());
        self.pagers[index] = before.clone();
        self.search = text.into();
        let Some(subject) = Subject::find(&self.item, s) else {
            return;
        };
        if !text.is_empty() {
            self.unfold_all(&subject);
        }
        let doc = self.doc(&subject);
        let at = self.pagers[index].index(&doc);
        let rows = search::starts(&self.prepared.matches(&doc, text));
        if let Some(row) = rows.iter().find(|row| **row >= at).or(rows.first()) {
            self.pagers[index].jump(&doc, *row);
        }
    }

    /// Whether the user has notes for the agent that is shown, and it can have them now.
    fn gives_notes(&self, s: &Snapshot) -> bool {
        if let Some(work) = self.work_of_folder(s) {
            return work.can_be_told() && noted_folder(work, s).is_some();
        }
        self.session_to_tell(s).is_some_and(|session| {
            let has_pr = || self.pr_to_tell(s, session).is_some();
            !session.state.is_over() && (has_pr() || has_folder_notes(s, session))
        })
    }

    /// The keys to list as hints. Those for switching between pull requests
    /// stand next to the pull request.
    pub fn available(&self, s: &Snapshot) -> Vec<Cmd> {
        let Some(subject) = Subject::find(&self.item, s) else {
            return vec![Cmd::Back];
        };
        let closed = self.details().map(|details| &details.closed);
        let may = |why: fn(&Closed) -> &Option<String>| {
            subject.story.is_some() && closed.is_none_or(|closed| why(closed).is_none())
        };
        let comment = self.comment(s);
        let is_mine = comment.is_some_and(|comment| comment.author.id == s.me.id);
        let may_comment = may(|closed| &closed.comments);
        let in_changes = self.tab == Tab::Changes;
        let has_changes = || self.doc(&subject).rows.iter().any(|row| row.starts_change);
        let in_code = |cmd| self.name_in_code(cmd, s).is_some();
        let work = self.work(s);
        let on_work = |cmd| {
            let mut keys = work.into_iter().flat_map(keys_for);
            keys.any(|(its, works)| its == cmd && works)
        };
        // A narrow window shows only the first ones, so the answers to its question lead.
        let copilot = work.and_then(|work| work.copilot.as_ref());
        let asks_copilot = copilot.is_some_and(|copilot| copilot.is_question);
        let checks_again = work.is_some_and(WorkView::can_check_again);
        let is_theirs = work.is_some_and(WorkView::can_be_handed_back);
        let in_talk = |cmd| self.name_in_talk(cmd, s).is_some();
        [
            (Cmd::Back, true),
            (Cmd::Approve, on_work(Cmd::Approve)),
            (Cmd::LeaveRest, on_work(Cmd::LeaveRest)),
            (Cmd::SendToTeam, on_work(Cmd::SendToTeam)),
            (Cmd::Rerun, asks_copilot && on_work(Cmd::Rerun)),
            (
                Cmd::WithoutCopilot,
                asks_copilot && on_work(Cmd::WithoutCopilot),
            ),
            (Cmd::Answer, on_work(Cmd::Answer)),
            (Cmd::Answer, self.tab == Tab::Agent && self.gives_notes(s)),
            (
                Cmd::Rerun,
                !asks_copilot && !checks_again && on_work(Cmd::Rerun),
            ),
            (
                Cmd::WithoutCopilot,
                !asks_copilot && on_work(Cmd::WithoutCopilot),
            ),
            (Cmd::Pause, on_work(Cmd::Pause)),
            (Cmd::TakeOver, is_theirs),
            (Cmd::Shell, is_theirs),
            (Cmd::Stop, on_work(Cmd::Stop)),
            (Cmd::TakeOver, !is_theirs && on_work(Cmd::TakeOver)),
            (Cmd::Rerun, checks_again),
            (Cmd::Comment, in_code(Cmd::Comment)),
            (Cmd::Answer, self.tab == Tab::Changes && self.gives_notes(s)),
            (Cmd::Approve, in_code(Cmd::Approve) || in_talk(Cmd::Approve)),
            (Cmd::Stop, in_code(Cmd::Stop) || in_talk(Cmd::Stop)),
            (Cmd::Comment, !in_changes && in_talk(Cmd::Comment)),
            (
                Cmd::Open,
                self.tab == Tab::Review && self.picks(Cmd::Open, &subject),
            ),
            (Cmd::Open, self.has_link(&subject)),
            (Cmd::Open, self.name_of_logs(s).is_some()),
            (Cmd::EditComment, self.may_set_check(s) == Some(true)),
            (Cmd::Reload, self.reading().is_some_and(Reading::lacks_text)),
            (
                Cmd::Edit,
                match self.code_at_cursor(s) {
                    Some(code) => code.is_ok(),
                    None => subject.story.is_some(),
                },
            ),
            (
                Cmd::Comment,
                !matches!(self.tab, Tab::Changes | Tab::Review) && may_comment,
            ),
            (
                Cmd::Browser,
                subject.story.is_some() || self.shown_page(&subject).is_some(),
            ),
            (Cmd::NextMatch, !self.search.is_empty()),
            (Cmd::OnlyNew, self.name_of_new(s).is_some()),
            (Cmd::NextChange, in_changes && has_changes()),
            // Without a line, the keys that lead to one come first.
            (Cmd::Comment, in_changes && in_talk(Cmd::Comment)),
            (
                Cmd::Open,
                self.tab != Tab::Review && self.picks(Cmd::Open, &subject),
            ),
            (Cmd::Filter, true),
            (Cmd::SelectLines, self.picks(Cmd::SelectLines, &subject)),
            (Cmd::Copy, self.picks(Cmd::Copy, &subject)),
            (Cmd::NextTab, subject.tabs().len() > 1),
            (Cmd::Answer, may_comment && comment.is_some()),
            (Cmd::EditComment, is_mine && may_comment),
            (Cmd::LogTime, may(|closed| &closed.time)),
        ]
        .into_iter()
        .filter_map(|(cmd, works)| works.then_some(cmd))
        .collect()
    }

    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    /// The pull request that is shown, and its place among all of them. `None` also if a work
    /// folder is in front.
    fn shown_pr<'a>(&self, subject: &Subject<'a>) -> Option<(usize, &'a Pr)> {
        let found = self.chosen_pr(subject);
        found.filter(|_| self.folder_in_front().is_none())
    }

    /// The one that the tabs for pull requests are about.
    fn chosen_pr<'a>(&self, subject: &Subject<'a>) -> Option<(usize, &'a Pr)> {
        let mut prs = subject.prs.iter().copied().enumerate();
        let chosen = prs.clone().find(|(_, pr)| Some(&pr.id) == self.pr.as_ref());
        chosen.or_else(|| prs.next())
    }

    /// The work under the cursor on the tab of agents. Between the works it is the first one,
    /// and at the terminals below them there is none.
    pub(in crate::ui) fn work<'a>(&self, s: &'a Snapshot) -> Option<&'a WorkView> {
        if self.tab != Tab::Agent {
            return None;
        }
        let works = Subject::find(&self.item, s)?.works;
        let part = self.row(s).map(|row| row.part).unwrap_or_default();
        if part.starts_with("session") {
            return None;
        }
        let is_at = |work: &&&WorkView| part.starts_with(&work::part(work.id));
        works.iter().find(is_at).or(works.first()).copied()
    }

    /// What its tab of agents is about, if a key means the same everywhere there.
    pub(in crate::ui) fn sole_agent<'a>(&self, s: &'a Snapshot) -> Option<SoleAgent<'a>> {
        let subject = Subject::find(&self.item, s).filter(|_| self.tab == Tab::Agent)?;
        match (&subject.works[..], &subject.sessions[..]) {
            ([work], []) => Some(SoleAgent::Work(work)),
            ([], [_, ..]) => Some(SoleAgent::Terminal),
            _ => None,
        }
    }

    /// The terminal under the cursor on the tab of agents. Above the first one it is the newest.
    pub(in crate::ui) fn session<'a>(&self, s: &'a Snapshot) -> Option<&'a Session> {
        if self.tab != Tab::Agent || self.work(s).is_some() {
            return None;
        }
        let sessions = Subject::find(&self.item, s)?.sessions;
        let part = self.row(s).map(|row| row.part).unwrap_or_default();
        let is_at = |session: &&&Session| part == format!("session {}", session.id);
        sessions.iter().find(is_at).or(sessions.last()).copied()
    }

    /// The work whose folder is in front, with what its agent has changed there so far.
    pub(in crate::ui) fn work_of_folder<'a>(&self, s: &'a Snapshot) -> Option<&'a WorkView> {
        let FolderOwner::Work(id) = self.folder_in_front()? else {
            return None;
        };
        s.works.iter().flatten().find(|work| work.id == id)
    }

    /// The agent in a terminal that gets the user's notes here: also the one whose work folder
    /// is in front.
    pub(in crate::ui) fn session_to_tell<'a>(&self, s: &'a Snapshot) -> Option<&'a Session> {
        if self.tab != Tab::Changes {
            return self.session(s);
        }
        let Some(ChangesOf::Folder(FolderOwner::Session(id))) = self.changes_of() else {
            return None;
        };
        s.sessions.iter().find(|session| session.id == id)
    }

    /// The pull request whose notes the agent in this terminal can get: one of its repo that has
    /// any, at best the one that was shown last. `None` if it only gets those on its work folder.
    pub(in crate::ui) fn pr_to_tell<'a>(
        &self,
        s: &'a Snapshot,
        session: &Session,
    ) -> Option<&'a Pr> {
        let prs = Subject::find(&self.item, s).map_or_else(Vec::new, |subject| subject.prs);
        let mut open: Vec<&Pr> = prs.into_iter().filter(|pr| pr.is_open()).collect();
        open.retain(|pr| pr.id.repo.eq_ignore_ascii_case(&session.repo));
        let has_notes = |pr: &&&Pr| {
            let mut drafts = s.reviews.iter().filter(|draft| draft.pr() == Some(&pr.id));
            drafts.any(ReviewDraft::has_notes)
        };
        let shown = open.iter().find(|pr| Some(&pr.id) == self.pr.as_ref());
        let noted = shown.filter(has_notes);
        let noted = noted.or_else(|| open.iter().find(has_notes));
        noted.or(shown).or(open.first()).copied()
    }

    /// The pull request whose page the browser opens here. In front of the texts
    /// of a story, that is the page of the story.
    fn shown_page<'a>(&self, subject: &Subject<'a>) -> Option<&'a Pr> {
        let (_, pr) = self.shown_pr(subject)?;
        (self.tab.is_for_pr() || subject.story.is_none()).then_some(pr)
    }

    /// The same, and whether its changes are in front.
    pub(in crate::ui) fn page<'a>(&self, s: &'a Snapshot) -> Option<(&'a Pr, bool)> {
        let pr = self.shown_page(&Subject::find(&self.item, s)?)?;
        Some((pr, self.tab == Tab::Changes))
    }

    /// The pull request whose comments are in front.
    pub(in crate::ui) fn pr_in_review<'a>(&self, s: &'a Snapshot) -> Option<&'a Pr> {
        let pr = self.shown_page(&Subject::find(&self.item, s)?)?;
        (self.tab == Tab::Review).then_some(pr)
    }

    /// Whether left and right go from one pull request or work folder to the other, and not to
    /// the next tab.
    fn has_several(&self, subject: &Subject) -> bool {
        self.in_turn(subject).len() > 1
    }

    fn at_the_end(&self, cmd: Cmd) -> &'static str {
        let in_folder = self.folder_in_front().is_some();
        match (cmd, in_folder) {
            (Cmd::MoveLeft, false) => FIRST_PR,
            (Cmd::MoveLeft, true) => FIRST_FOLDER,
            (_, false) => LAST_PR,
            (_, true) => LAST_FOLDER,
        }
    }

    /// Unlike `Tab`, left and right stop at the ends.
    fn tab_beside(&self, cmd: Cmd, subject: &Subject) -> Option<Tab> {
        let mut tabs = subject.tabs().into_iter();
        match cmd {
            _ if self.has_several(subject) => None,
            Cmd::MoveLeft => tabs.rfind(|tab| tab.index() < self.tab.index()),
            _ => tabs.find(|tab| tab.index() > self.tab.index()),
        }
    }

    /// What is to the left or right on the tabs that show one pull request or work folder.
    fn neighbor(&self, cmd: Cmd, subject: &Subject) -> Option<ChangesOf> {
        let shown = self.changes_of()?;
        let mut all = self.in_turn(subject);
        let index = all.iter().position(|one| *one == shown)?;
        let index = match cmd {
            Cmd::MoveLeft => index.checked_sub(1)?,
            _ => index + 1,
        };
        (index < all.len()).then(|| all.swap_remove(index))
    }

    fn details(&self) -> Option<&StoryDetails> {
        self.reading.as_ref().and_then(Reading::details)
    }

    /// The text of the open tab as it was drawn last.
    fn doc(&self, subject: &Subject) -> Rc<Doc> {
        self.prepared_text(subject, &self.drawn.get())
    }

    fn prepared_text(&self, subject: &Subject, context: &Context) -> Rc<Doc> {
        let steps = || {
            let steps = self.steps.borrow();
            let steps = steps
                .iter()
                .map(|step| format!("{} {}", step.key, step.what));
            steps.collect::<Vec<_>>().into_iter()
        };
        let times = match self.tab {
            // These can be long, so they are kept as long as they look the same.
            Tab::Changes => {
                let of = |at: fn(PrId) -> domain::Subject| {
                    let at = self.pr().cloned().map(at)?;
                    let state = self.looks.state(&at, context.now, context.theme)?;
                    Some(state.0)
                };
                let in_folder = self.folder_in_front().map(domain::Subject::FolderChanges);
                let in_folder =
                    in_folder.and_then(|at| self.looks.state(&at, context.now, context.theme));
                let in_folder = in_folder.map(|(text, _)| text);
                // The ages of the comments. A minute is as exact as they are.
                let minute = (context.now.as_second() / 60).to_string();
                let has_ages = self.pr().is_some_and(|pr| self.has_comments(pr))
                    || self.seen_before(subject.snapshot).is_some();
                let since = self.wants_since();
                let since = since.and_then(|at| self.looks.state(&at, context.now, context.theme));
                let states = [
                    in_folder,
                    of(domain::Subject::Changes),
                    of(domain::Subject::Talk),
                    of(domain::Subject::Hints),
                    of(domain::Subject::Split),
                ];
                let hints = self.pr().and_then(|pr| self.looks.hints(pr));
                let hints = hints.map(|known| words::age(context.now, known.at));
                let split = self.pr().and_then(|pr| self.looks.split(pr));
                let split = split.map(|known| words::age(context.now, known.at));
                states
                    .into_iter()
                    .chain([
                        since.map(|(text, _)| text),
                        has_ages.then_some(minute),
                        hints,
                        split,
                    ])
                    .flatten()
                    .collect()
            }
            Tab::Story => story::times(subject.story, self.details(), context.now),
            Tab::Agent => {
                let sessions = subject.sessions.iter();
                let sessions = sessions.map(|session| words::age(context.now, session.since));
                let works = subject.works.iter();
                let works = works.flat_map(|work| {
                    let merge = half_merge::place(work, subject.snapshot);
                    work::times(work, merge.as_ref(), &self.looks, context)
                });
                sessions.chain(works).chain(steps()).collect()
            }
            Tab::Overview => steps().chain([context.now.to_string()]).collect(),
            _ => vec![context.now.to_string()],
        };
        let basis = Basis {
            tab: self.tab,
            of: self.changes_of(),
            width: context.width,
            theme: context.theme,
            times,
        };
        self.prepared.doc(basis, || self.text(subject, context))
    }

    fn text(&self, subject: &Subject, context: &Context) -> Doc {
        let mut doc = Doc::new(context.width, context.theme);
        let pr = self.shown_pr(subject).map(|(_, pr)| pr);
        match (self.tab, pr) {
            (Tab::Overview, _) => {
                let steps = self.steps.borrow();
                overview::draw(&mut doc, subject, &self.looks, &steps, context);
            }
            (Tab::Story, _) => {
                if let Some(story) = subject.story {
                    match self.details() {
                        Some(details) => whole::draw(&mut doc, story, details, context),
                        None => story::draw(&mut doc, story, context),
                    }
                    talk::draw(&mut doc, subject);
                }
            }
            (Tab::Agent, _) if subject.works.is_empty() => {
                agent::draw(&mut doc, subject, &self.steps.borrow(), context);
            }
            (Tab::Agent, _) => {
                let steps = self.steps.borrow();
                for work in &subject.works {
                    let merge = half_merge::place(work, subject.snapshot);
                    work::draw(
                        &mut doc,
                        (work, merge.as_ref()),
                        &self.looks,
                        &steps,
                        context,
                    );
                    doc.gap();
                }
                agent::draw_below(&mut doc, &subject.sessions, context);
            }
            (Tab::Changes, Some(pr)) => {
                let mut drafts = subject.snapshot.reviews.iter();
                let reader = changes::Reader {
                    me: subject.snapshot.github_me.as_ref(),
                    folds: self.picked.files(&ChangesOf::Pr(pr.id.clone())),
                    draft: drafts.find(|draft| draft.pr() == Some(&pr.id)),
                };
                let state = changes::State {
                    shown: self.shown_changes(),
                    since: self.wants_since(),
                    seen: self.seen_before(subject.snapshot),
                };
                changes::draw(&mut doc, (pr, &state), &self.looks, &reader, context);
            }
            (Tab::Review, Some(pr)) => {
                let reader = self.reader(subject, pr);
                review::draw(&mut doc, pr, &self.looks, &reader, context);
            }
            (Tab::Checks, Some(pr)) => {
                checks::draw(&mut doc, subject, pr, &self.looks, context);
            }
            (_, None) => match (subject.run, self.folder_in_front()) {
                (Some(run), _) => checks::draw_run(&mut doc, run, Some(&self.looks), context),
                (None, Some(owner)) => {
                    let reader = folder::FolderReader {
                        folds: self.picked.files(&ChangesOf::Folder(owner)),
                        drafts: &subject.snapshot.reviews,
                    };
                    folder::draw(&mut doc, (subject, owner), &self.looks, &reader, context);
                }
                (None, _) => doc.prose_note(&subject.no_prs()),
            },
        }
        doc.trim_end();
        doc
    }
}

/// Whether there are notes on a work folder of its repo. Only a look into its own says which
/// branch that is at.
fn has_folder_notes(s: &Snapshot, session: &Session) -> bool {
    s.reviews.iter().any(|draft| match &draft.of {
        NotesOf::Folder(at) => at.repo().eq_ignore_ascii_case(&session.repo),
        NotesOf::Pr(_) => false,
    })
}
