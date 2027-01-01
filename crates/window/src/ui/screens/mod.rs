//! The screens, and what each of them has to do.
//!
//! Every screen has its own file with a `screen()` function. [`all`] is the
//! only place where they are listed.

pub mod above;
mod agents;
mod backlog;
mod board;
pub mod detail;
pub mod dragging;
pub mod failure;
pub mod half_merge;
pub(super) mod help;
mod list;
mod log;
pub mod looks;
pub(super) mod new_story;
pub(super) mod new_there;
mod noticed;
mod numbers;
mod pipelines;
pub(super) mod post;
pub(super) mod prompt;
pub mod proof;
pub(super) mod put_aside;
pub(in crate::ui) mod queue;
pub(super) mod report;
pub(super) mod repos;
pub(super) mod rules;
pub(super) mod slides;
pub(super) mod start_agent;
mod table;
pub mod top_page;
pub(in crate::ui) mod words;
mod work;

pub(super) use agents::story_of_session;
pub(super) use board::ways_of;
pub(super) use words::{
    GITHUB, NO_SPRINTS, is_about_connection, may_not, misses, needs_user, not_connected,
    not_loaded, notice, session_mark,
};

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::Rect;
use uuid::Uuid;

use super::app::Effect;
use super::hits::{Hits, Pane, Spot};
use super::theme::Theme;
use super::{Cmd, ScreenId};
use crate::domain::noticed::{NoticedId, NoticedPutAway};
use crate::domain::put_aside::AsideEntry;
use crate::domain::work::WorkId;
use crate::domain::{Action, Doubt, ItemRef, Snapshot, StoryKey, Subject, WorkList, too_long_ago};
use looks::Looks;

/// What a screen needs to draw itself.
pub struct View<'a> {
    pub snapshot: &'a Snapshot,
    /// What the snapshot asks of the user.
    pub work: &'a WorkList,
    /// What [`Screen::looks_at`] named, as far as it is here.
    pub looks: &'a Looks,
    /// The numbers of sessions that share their name with another one.
    pub numbers: &'a BTreeMap<Uuid, usize>,
    pub now: Timestamp,
    /// For dates and times of day.
    pub time_zone: &'a TimeZone,
    pub theme: Theme,
    /// Whether the open form waits for an answer, so that no key changes it.
    pub is_on_its_way: bool,
    /// Add here what can be clicked.
    pub hits: &'a Hits,
}

impl View<'_> {
    /// Whoever waits since before this has waited too long.
    pub fn too_long_ago(&self) -> Timestamp {
        too_long_ago(self.now, self.time_zone)
    }
}

/// A column, a sprint or the backlog, where the chosen stories can go.
pub struct Way {
    /// What a list to choose from says about it.
    pub label: String,
    /// What the user chooses by. If it changes, the choice is out of date.
    pub name: String,
    pub action: Action,
}

/// Something that the user can put away, and what the question about it says.
pub struct PutAway {
    pub question: Vec<String>,
    pub what: NoticedPutAway,
}

/// The part between the first two rows and the message line.
///
/// Screens hold only their own state, such as the cursor. They get the newest
/// snapshot with every call and never see a missing one.
///
/// # Sending actions
///
/// Return [`Effect::act`]. The app gives the action its number, asks the user if
/// the engine wants a confirmation, and shows the outcome. Screens never see an
/// outcome; the next snapshot shows what became of the action.
pub trait Screen {
    /// `area` is at least 78 columns wide. Use [`text::clean`] on everything
    /// from the snapshot. To know the height in `on_cmd`, for example for half
    /// a page, remember it here in a [`Cell`](std::cell::Cell).
    ///
    /// [`text::clean`]: super::text::clean
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View);

    /// Runs a command. The app keeps `CommandPrompt`, `Filter`, `Help`, `Show`,
    /// `Sync`, `Undo`, `Quit` and `Shutdown` for itself, and `Open`
    /// if [`current`](Self::current) names an item. For a key without a use,
    /// leave [`notice`](words::notice) as the answer.
    fn on_cmd(&mut self, cmd: Cmd, snapshot: &Snapshot) -> Vec<Effect>;

    /// The action that the command would send now, and `None` if none. A click
    /// on the command counts only as long as this stays the same.
    fn plan(&self, cmd: Cmd, snapshot: &Snapshot) -> Option<Action>;

    /// The stories that are selected for an action on all of them.
    fn selected(&self, _snapshot: &Snapshot) -> Vec<StoryKey> {
        Vec::new()
    }

    /// The actions to list as hints, most important first. The app puts `Back`
    /// before them, and `Open` behind `Filter` if there is an item to open.
    fn available(&self, snapshot: &Snapshot) -> Vec<Cmd>;

    /// What `Back` does now, if it doesn't lead back.
    fn name_of_back(&self) -> Option<&'static str> {
        None
    }

    /// Whether `Back` still has something to do on this screen.
    fn ends_something(&self) -> bool {
        self.name_of_back().is_some()
    }

    /// Called with every character typed after `/`, and with an empty text to
    /// clear the filter. The screen shows which filter is on.
    fn set_filter(&mut self, filter: &str);

    /// Drop what is chosen for a change: the user turned to another story, or the
    /// next stories are of another account, even if their keys are the same.
    fn forget_items(&mut self) {}

    /// Puts the cursor on something that `draw` made clickable. `false` if it
    /// is gone, and for what this screen does not have. The view stays as it is.
    fn select(&mut self, spot: &Spot, snapshot: &Snapshot) -> bool;

    /// Scrolls so many lines down, or up if negative. Only a cursor that would
    /// leave the view comes along.
    fn wheel(&mut self, pane: &Pane, lines: isize, snapshot: &Snapshot);

    /// The story, pull request or run under the cursor, which `Enter` opens.
    fn current(&self, _snapshot: &Snapshot) -> Option<ItemRef> {
        None
    }

    /// The work of an agent under the cursor.
    fn work(&self, _snapshot: &Snapshot) -> Option<WorkId> {
        None
    }

    /// What it shows that is too long for a snapshot. The app reads it.
    fn looks_at(&self, _snapshot: &Snapshot) -> Vec<Subject> {
        Vec::new()
    }

    /// The session under the cursor, which `Enter` opens as a terminal.
    fn session(&self, _snapshot: &Snapshot) -> Option<Uuid> {
        None
    }

    /// Whether a filter is on, and the cursor can go from match to match.
    fn has_match(&self, _snapshot: &Snapshot) -> bool {
        false
    }

    /// What the cursor is on if nobody knows whether it was made, which
    /// [`Cmd::Approve`] settles for the user.
    fn doubt(&self, _snapshot: &Snapshot) -> Option<Doubt> {
        None
    }

    /// The places that [`Cmd::Status`] or [`Cmd::ToSprint`] offers, as far as the chosen
    /// stories can go there.
    fn ways(&self, _cmd: Cmd, _snapshot: &Snapshot) -> Vec<Way> {
        Vec::new()
    }

    /// The report of what was done has commands that no other screen knows.
    fn report(&self) -> Option<&report::ReportScreen> {
        None
    }

    fn report_mut(&mut self) -> Option<&mut report::ReportScreen> {
        None
    }

    /// The check of the repos has these too.
    fn repos(&self) -> Option<&repos::ReposScreen> {
        None
    }

    /// So have the rules that an AI suggests.
    fn rules(&self) -> Option<&rules::RulesScreen> {
        None
    }

    /// So have the slides for a demo.
    fn slides(&self) -> Option<&slides::SlidesScreen> {
        None
    }

    fn slides_mut(&mut self) -> Option<&mut slides::SlidesScreen> {
        None
    }

    /// What the cursor is on that [`Cmd::Stop`] can delete for good.
    fn put_away(&self) -> Option<PutAway> {
        None
    }

    /// The saved work under the cursor, which `Enter` opens.
    fn put_aside(&self) -> Option<AsideEntry> {
        None
    }

    /// What agents noticed that the cursor is on, for a new story.
    fn noticed(&self) -> Vec<NoticedId> {
        Vec::new()
    }

    /// What a key does here, if that isn't what it does elsewhere.
    fn name_of(&self, _cmd: Cmd) -> Option<&'static str> {
        None
    }

    /// Why a command that isn't possible now isn't, in a few words. `None` if this screen has
    /// no reason of its own.
    fn why_not(&self, _cmd: Cmd) -> Option<&'static str> {
        None
    }

    /// For stories that the mouse can drag here.
    fn drags(&self) -> Option<&dyn dragging::Drags> {
        None
    }

    /// Whether the screen says that a service is not connected, so that the
    /// message line need not.
    fn says_not_connected(&self, _snapshot: &Snapshot) -> bool {
        false
    }

    /// A text for the message line. The app takes it after every command.
    fn take_notice(&mut self) -> Option<String> {
        None
    }
}

/// A screen with its place in the program.
pub struct Page {
    pub id: ScreenId,
    pub name: &'static str,
    pub screen: Box<dyn Screen>,
}

impl Page {
    pub fn new(id: ScreenId, name: &'static str, screen: Box<dyn Screen>) -> Self {
        Self { id, name, screen }
    }
}

/// Every screen, in the order of the header. The first one opens at the start.
pub fn all() -> Vec<Page> {
    vec![
        Page::new(ScreenId::Work, "My work", work::screen()),
        Page::new(ScreenId::Board, "Board", board::screen()),
        Page::new(ScreenId::Backlog, "Backlog", backlog::screen()),
        Page::new(ScreenId::Pipelines, "Pipelines", pipelines::screen()),
        Page::new(ScreenId::Agents, "Agents", agents::screen()),
        Page::new(ScreenId::Queue, "Queue", queue::screen()),
        Page::new(ScreenId::Log, "Log", log::screen()),
        Page::new(ScreenId::Report, "Report", report::screen()),
        Page::new(ScreenId::Slides, "Slides", slides::screen()),
        Page::new(ScreenId::Noticed, "Noticed", noticed::screen()),
        Page::new(ScreenId::Numbers, "Numbers", numbers::screen()),
        Page::new(ScreenId::PutAside, "Saved work", put_aside::screen()),
        Page::new(ScreenId::Repos, "Repos", repos::screen()),
        Page::new(ScreenId::Rules, "Rules", rules::screen()),
    ]
}
