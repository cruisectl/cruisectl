//! What each part of the last frame stands for, so that it can be clicked.
//!
//! Whoever draws something adds its area here. A target names what is meant,
//! such as the key of a story and never the number of a row, because the data
//! can change between the frame and the click.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::layout::{Position, Rect};
use uuid::Uuid;

use super::Cmd;
use super::layout::{Border, Flow, PaneId};
use super::saving::Format;
use super::screens::detail::Link;
use crate::domain::noticed::NoticedId;
use crate::domain::numbers::{Ran, StopKind};
use crate::domain::put_aside::AsideId;
use crate::domain::repo_check::RepoNeed;
use crate::domain::report::ReportOf;
use crate::domain::rule::RuleSuggestion;
use crate::domain::slides::AgentsOnSlides;
use crate::domain::{Action, Cause, ItemRef, Snapshot, StatusId, StoryKey};
use crate::protocol::UndoOffer;

/// What a click does.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// Nothing, and it hides what lies behind.
    Nothing,
    /// The same as the key for the command.
    Cmd(Cmd),
    /// The same for a command that changes something, and what it was about to
    /// do when it was drawn.
    Change(Cmd, Box<Plan>),
    /// The same as typing this command.
    Typed(&'static str),
    /// Writes this command into the command line, for whoever mistyped it.
    Suggested(&'static str),
    /// Undoes this change, if it is still the latest one.
    Undo(UndoOffer),
    /// Ends the muting of notifications, also if the key would begin it by now.
    Unmute,
    /// Restarts a stopped engine, whatever its key is.
    Restart,
    /// The same as this key, in the prompt or in a dialog.
    Key(KeyEvent),
    /// Writes this into the prompt.
    Text(&'static str),
    /// Fills in this command.
    Completion(&'static str),
    /// Puts the cursor into a text of which `limit` columns are visible.
    Input {
        text: String,
        limit: usize,
    },
    /// Selects something on the screen.
    Spot(Spot),
    /// Selects the row, or opens the link with this number in it.
    Row(RowId, Option<usize>),
    /// Opens this link, wherever it stands by now.
    Link(Link),
    /// Opens the page of something that was done.
    Deed(String),
    /// Opens this, wherever the user is.
    Item(ItemRef),
    /// Leads back from the open story to this one before it, or else to the screen, whatever
    /// is searched or selected.
    BackTo(Option<ItemRef>),
    /// Opens what a message of the engine is about, or the first list if it's about more
    /// than one.
    News(Option<Cause>),
    /// Saves the open page of the report as such a file.
    SaveReport(Format),
    /// Writes the slides into this file. `None` if nobody was asked about agents yet.
    SaveSlides(PathBuf, Option<AgentsOnSlides>),
    CopySlides(AgentsOnSlides),
    /// Let an AI write the slides, also those with a text of the user or only the others.
    WriteSlides {
        also_own: bool,
    },
    /// Shows the slides about this.
    OpenSlides(ReportOf),
    /// Opens a shell in this folder.
    Folder(PathBuf),
    /// Opens this in a new pane.
    NewPane(NewPane, PaneStart),
    /// The option of a dialog with this ID.
    Choice(String),
    /// A row of the form for a new story or a comment, of whose value `limit` columns are
    /// visible.
    Field {
        row: usize,
        limit: usize,
    },
    /// Does this with a story that Jira doesn't show.
    Unsaved(Uuid, StoryStep),
    /// Goes on with a comment or logged time that Jira doesn't have.
    Post(Uuid),
    /// Does this with a sprint.
    Sprint(SprintStep),
    /// Moves stories to the sprint or column with this name, or to the backlog, if the
    /// command would still offer the same.
    Way(Cmd, String, Box<Plan>),
    /// A part that the wheel can scroll.
    Pane(Pane),
    /// Chooses the pane, or moves it.
    Title(PaneId),
    /// Makes the panes beside it larger or smaller.
    Border(Border),
    /// Opens the tab of panes with this place in the line.
    PaneTab(usize),
}

/// Where a new pane goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewPane {
    /// In this direction from the pane with the focus.
    Beside(Flow),
    /// Into a tab of its own.
    Tab,
}

/// What a new pane begins with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneStart {
    /// The list of sessions.
    List,
    Session(Uuid),
    /// A new shell in this folder.
    Shell(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoryStep {
    LookAgain,
    CreateAnyway,
    Drop,
    /// Stops the AI that writes it.
    StopAi,
}

/// The sprints are named by their IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SprintStep {
    Create,
    Start(u64),
    Complete(u64),
}

/// What a command would send, and from where the stories would leave.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub action: Action,
    /// The sprints of its stories. "Last" is a place in each of them, which the
    /// action itself does not name.
    sprints: Vec<Option<u64>>,
    /// The status of a card that goes to another column.
    from: Option<StatusId>,
}

impl Plan {
    pub fn new(action: Action, s: &Snapshot) -> Self {
        let is_moved = |key: &StoryKey| match &action {
            Action::Rank { key: moved, .. } | Action::MoveStory { key: moved, .. } => moved == key,
            Action::SetSprint { keys, .. } => keys.contains(key),
            Action::Undo { .. } | Action::SkipUndo => false,
        };
        let stories = s.stories.iter().filter(|story| is_moved(&story.key));
        let is_card = matches!(action, Action::MoveStory { .. });
        let card = stories.clone().next().filter(|_| is_card);
        let from = card.map(|card| card.status.id.clone());
        let sprints = stories.map(|story| story.sprint).collect();
        Self {
            action,
            sprints,
            from,
        }
    }
}

/// Something on a screen that can be selected.
#[derive(Debug, Clone, PartialEq)]
pub enum Spot {
    Item(ItemRef),
    /// An entry of the log: its time, and how many older ones have the same.
    Entry(Timestamp, usize),
    /// The name of a section, or a hint at what is hidden. It leads to an item
    /// but does not open it.
    Near(Box<Spot>),
    Column(ColumnId),
    Session(Uuid),
    /// Something that was done, in the report.
    Done(RowId),
    /// A repo of the settings, by its name.
    Repo(String),
    /// One of the things that a repo should have.
    RepoPoint(RepoNeed),
    /// A repo that rules are suggested for, by its name.
    RulesOf(String),
    Rule(RuleRow),
    Noticed(NoticedRow),
    /// A story that has a slide or could have one.
    Slide(RowId),
    Aside(AsideRow),
    Number(NumberRow),
}

/// A row in the list of what was put aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsideRow {
    /// Something that nobody could read: its path, and which one with this path it is, from 0.
    Unread(String, usize),
    One(AsideId),
}

/// A row of the numbers about agents that work by themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumberRow {
    /// One with this name.
    Figure(&'static str),
    Reason(StopKind),
    /// All numbers of this program and model.
    Agent(Ran),
    /// All numbers of this repo.
    Repo(String),
}

/// A row on the page with the rules for a repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleRow {
    /// The user can decide about it.
    Suggested(Box<RuleSuggestion>),
    /// The user doesn't want it.
    Declined(Box<RuleSuggestion>),
    /// What one of these comes from, by its place.
    Behind(Box<RuleRow>, usize),
    /// Why the AI suggests this one, in its own words.
    Why(Box<RuleRow>),
    /// Why the last look that nobody asked for came to nothing.
    LastLook,
    /// What the user can't see here, by its place.
    Missing(usize),
}

/// A row in the list of what agents noticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticedRow {
    /// A group, by its oldest one.
    Group(NoticedId),
    /// One of a group that shows all of them.
    One(NoticedId),
    /// What is missing of a story, by the first of its steps.
    Gap(Uuid),
    /// Another sentence about what is missing, by its place.
    Missing(usize),
}

/// A row of a text, described by what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowId {
    pub part: String,
    /// Rows from the start of the part.
    pub offset: usize,
    pub text: String,
}

/// A column of the board: its name, and how many before it have the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnId(pub String, pub usize);

/// What the wheel scrolls.
#[derive(Debug, Clone, PartialEq)]
pub enum Pane {
    /// The only list of a screen.
    List,
    Column(ColumnId),
    /// The terminal of this session.
    Session(Uuid),
    /// The text of the detail view.
    Text,
    Help,
    Dialog,
}

impl Spot {
    /// Something that leads to this one.
    #[must_use]
    pub fn near(self) -> Self {
        Self::Near(Box::new(self))
    }
}

impl Target {
    pub fn key(code: KeyCode) -> Self {
        Self::Key(KeyEvent::from(code))
    }

    /// Whether it belongs to a prompt or a dialog and not to a screen.
    pub fn is_for_text(&self) -> bool {
        matches!(
            self,
            Self::Key(_) | Self::Text(_) | Self::Completion(_) | Self::Input { .. }
        )
    }

    pub fn item(item: ItemRef) -> Self {
        Self::Spot(Spot::Item(item))
    }
}

#[derive(Debug, Clone)]
pub struct Hit {
    pub area: Rect,
    pub target: Target,
}

/// The areas of one frame, in places of the whole window. Of those that lie on
/// top of each other, the last one counts.
#[derive(Debug, Default)]
pub struct Hits {
    all: RefCell<Vec<Hit>>,
    chosen: Cell<Option<Rect>>,
}

impl Hits {
    pub fn clear(&self) {
        self.all.borrow_mut().clear();
        self.chosen.take();
    }

    /// Leaves none here.
    #[must_use]
    pub fn take(&self) -> Self {
        Self {
            all: RefCell::new(self.all.take()),
            chosen: Cell::new(self.chosen.take()),
        }
    }

    pub fn add(&self, area: Rect, target: Target) {
        if !area.is_empty() {
            self.all.borrow_mut().push(Hit { area, target });
        }
    }

    /// Parts of a row that stand beside each other, each with its columns.
    pub fn add_row(&self, row: Rect, parts: impl IntoIterator<Item = (usize, Option<Target>)>) {
        let mut x = row.x;
        for (columns, target) in parts {
            let width = u16::try_from(columns).unwrap_or(u16::MAX);
            let area = Rect { x, width, ..row }.intersection(row);
            if let Some(target) = target {
                self.add(area, target);
            }
            x = x.saturating_add(width);
        }
    }

    /// Call this for the row or the card with the cursor, unless the terminal shows its
    /// own cursor there. Screen readers read it after an arrow key. Of several, the last
    /// one counts.
    pub fn choose(&self, area: Rect) {
        if !area.is_empty() {
            self.chosen.set(Some(area));
        }
    }

    /// What was drawn so far lies behind something else.
    pub fn forget_chosen(&self) {
        self.chosen.take();
    }

    /// The row with the cursor, or all rows of the card.
    pub fn chosen(&self) -> Option<Rect> {
        self.chosen.get()
    }

    /// Whether a click somewhere does this.
    pub fn has(&self, target: &Target) -> bool {
        let is_it = |hit: &Hit| hit.target == *target;
        let on_top = |hit: &Hit| {
            self.at(hit.area.as_position())
                .is_some_and(|top| is_it(&top))
        };
        self.all
            .borrow()
            .iter()
            .any(|hit| is_it(hit) && on_top(hit))
    }

    /// What was drawn on top there.
    pub fn at(&self, place: Position) -> Option<Hit> {
        let hits = self.all.borrow();
        let hit = hits.iter().rev().find(|hit| hit.area.contains(place));
        hit.cloned()
    }

    /// What the wheel scrolls there. Nothing behind a dialog.
    pub fn pane_at(&self, place: Position) -> Option<Pane> {
        let hits = self.all.borrow();
        let mut here = hits.iter().rev().filter(|hit| hit.area.contains(place));
        here.find_map(|hit| match &hit.target {
            Target::Nothing => Some(None),
            Target::Pane(pane) => Some(Some(pane.clone())),
            _ => None,
        })
        .flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hits: &Hits, x: u16, y: u16) -> Option<Target> {
        hits.at(Position::new(x, y)).map(|hit| hit.target)
    }

    #[test]
    fn the_last_area_counts() {
        let hits = Hits::default();
        hits.add(Rect::new(0, 0, 10, 10), Target::Pane(Pane::List));
        hits.add(Rect::new(2, 2, 4, 1), Target::Cmd(Cmd::Open));
        hits.add(Rect::new(4, 0, 9, 9), Target::Nothing);

        assert_eq!(at(&hits, 2, 2), Some(Target::Cmd(Cmd::Open)));
        assert_eq!(at(&hits, 4, 2), Some(Target::Nothing));
        assert_eq!(at(&hits, 0, 9), Some(Target::Pane(Pane::List)));
        assert_eq!(at(&hits, 0, 10), None);
        assert_eq!(hits.pane_at(Position::new(2, 2)), Some(Pane::List));
        assert_eq!(hits.pane_at(Position::new(4, 2)), None);
        hits.clear();
        assert_eq!(at(&hits, 2, 2), None);
    }

    #[test]
    fn what_had_no_room_is_not_where_the_cursor_goes() {
        let hits = Hits::default();
        hits.choose(Rect::new(3, 4, 5, 1));
        hits.choose(Rect::default());
        assert_eq!(hits.chosen(), Some(Rect::new(3, 4, 5, 1)));
    }

    #[test]
    fn only_what_is_on_top_can_be_clicked() {
        let hits = Hits::default();
        let open = Target::Cmd(Cmd::Open);
        hits.add(Rect::new(2, 2, 4, 1), open.clone());
        assert!(hits.has(&open));
        hits.add(Rect::new(0, 0, 9, 9), Target::Nothing);
        assert!(!hits.has(&open));
    }

    #[test]
    fn the_parts_of_a_row_end_with_it() {
        let hits = Hits::default();
        let open = || Some(Target::Cmd(Cmd::Open));
        let back = || Some(Target::Cmd(Cmd::Back));
        hits.add_row(Rect::new(5, 1, 6, 1), [(2, open()), (1, None), (9, back())]);

        let row: Vec<_> = (4..13).map(|x| at(&hits, x, 1)).collect();
        let (o, b) = (open(), back());
        assert_eq!(
            row,
            [
                None,
                o.clone(),
                o,
                None,
                b.clone(),
                b.clone(),
                b,
                None,
                None
            ]
        );
    }
}
