//! The active sprint on the columns of the board, or all its stories if it has
//! no sprints.

mod card;
mod columns;
mod cursor;
mod dragging;
mod draw;
mod facts;
mod filter;
mod status;
mod window;

use std::cell::RefCell;

use ratatui::Frame;
use ratatui::layout::Rect;

use super::dragging::{Drags, Held};
use super::words::{CLEAR_FILTER, before_jira, denied, no_active_sprint, no_stories, notice};
use super::{Screen, View, Way};
use crate::domain::{Action, ItemRef, Right, Snapshot, StoryKey};
use crate::ui::Cmd;
use crate::ui::app::Effect;
use crate::ui::hits::{Pane, Spot};
use crate::ui::notices::nothing_matches;
use crate::ui::text::{clean, fit};
use columns::{Board, column_of};
use cursor::Cursor;
use dragging::Shown;
use draw::{Painter, Scroll};
use facts::Facts;

const NO_WAY: &str = "No card can go to another column.";
const NO_OTHER: &str = "There is no other column.";

pub(super) fn screen() -> Box<dyn Screen> {
    Box::new(BoardScreen::default())
}

#[derive(Default)]
struct BoardScreen {
    /// Drawing settles it too, so that it knows where its card was last seen.
    cursor: RefCell<Cursor>,
    filter: String,
    /// The cursor from before the filter, until it or a card is moved.
    unfiltered: RefCell<Option<Cursor>>,
    scroll: Scroll,
    /// The card that the mouse holds.
    held: RefCell<Option<Held>>,
    shown: RefCell<Shown>,
    notice: Option<String>,
}

impl Screen for BoardScreen {
    fn draw(&self, frame: &mut Frame, area: Rect, view: &View) {
        let board = Board::new(view.snapshot, &self.filter);
        if let Some(text) = self.instead_of(&board, view.snapshot) {
            frame.render_widget(fit(&text, usize::from(area.width)), area);
            return;
        }
        let cursor = self.cursor.borrow().settled(&board);
        let painter = Painter {
            view,
            board: &board,
            cursor: &cursor,
            filter: &self.filter,
            scroll: &self.scroll,
            facts: Facts::new(view),
            is_holding: self.held.borrow().is_some(),
            shown: RefCell::default(),
        };
        painter.draw(frame, area);
        self.shown.replace(painter.shown.into_inner());
        self.mark_target(frame, area, view, &board);
        let cursor = match self.scroll.take_dragged() {
            Some(row) => cursor.in_row(&board, row),
            None => cursor,
        };
        self.cursor.replace(cursor);
    }

    fn on_cmd(&mut self, cmd: Cmd, snapshot: &Snapshot) -> Vec<Effect> {
        let board = Board::new(snapshot, &self.filter);
        let cursor = self.cursor.borrow().settled(&board);
        let refused = refused(snapshot, &cursor);
        let action = self.plan(cmd, snapshot);
        if action.is_some() {
            self.unfiltered.take();
        }
        let is_move = cmd.goes_through_rows();
        match cmd {
            Cmd::Back => self.set_filter(""),
            Cmd::CardLeft | Cmd::CardRight if action.is_some() => {}
            Cmd::CardLeft | Cmd::CardRight | Cmd::Status => {
                self.notice = refused.or_else(|| Some(stuck(cmd, &cursor, &board).into()));
            }
            // What cannot be seen does not move.
            _ if is_move && self.instead_of(&board, snapshot).is_some() => {}
            Cmd::ScrollDown | Cmd::ScrollUp | Cmd::Center
                if self.scroll.shows_all(&board, cursor.column) =>
            {
                self.notice = notice(cmd, false);
            }
            Cmd::ScrollDown => self.scroll.turn_wheel(cursor.column, 1, true),
            Cmd::ScrollUp => self.scroll.turn_wheel(cursor.column, -1, true),
            Cmd::Center => self.scroll.center(),
            Cmd::PageDown | Cmd::PageUp => {
                let count = board
                    .columns
                    .get(cursor.column)
                    .map_or(0, |x| x.cards.len());
                let is_down = cmd == Cmd::PageDown;
                let row = self.scroll.turn_page(cursor.column, count, is_down);
                self.cursor.replace(cursor.in_row(&board, row));
                self.unfiltered.take();
            }
            _ => {
                let is_filtered = !self.filter.is_empty();
                let moved = cursor
                    .moved(cmd, &board, self.scroll.half_page())
                    .or_else(|| is_filtered.then(|| cursor.to_match(cmd, &board)).flatten());
                let is_hidden = self.instead_of(&board, snapshot).is_some();
                match moved {
                    // What cannot be seen does not move.
                    Some(_) if is_hidden => {}
                    Some(moved) => {
                        self.cursor.replace(moved);
                        self.unfiltered.take();
                    }
                    None => self.notice = notice(cmd, is_filtered),
                }
            }
        }
        action.map(Effect::act).into_iter().collect()
    }

    fn plan(&self, cmd: Cmd, snapshot: &Snapshot) -> Option<Action> {
        let board = Board::new(snapshot, &self.filter);
        let cursor = self.cursor.borrow().settled(&board);
        let to = match cmd {
            _ if cursor.story.is_none() || refused(snapshot, &cursor).is_some() => None,
            Cmd::CardLeft => board.before(cursor.column),
            Cmd::CardRight => board.after(cursor.column),
            _ => None,
        };
        move_card(&board, cursor.story.as_ref(), to)
    }

    fn has_match(&self, snapshot: &Snapshot) -> bool {
        !self.filter.is_empty() && self.current(snapshot).is_some()
    }

    fn name_of_back(&self) -> Option<&'static str> {
        (!self.filter.is_empty()).then_some(CLEAR_FILTER)
    }

    fn available(&self, snapshot: &Snapshot) -> Vec<Cmd> {
        let plans = |cmd| self.plan(cmd, snapshot).is_some();
        [
            (Cmd::CardRight, plans(Cmd::CardRight)),
            (Cmd::Filter, true),
            (Cmd::CardLeft, plans(Cmd::CardLeft)),
            (Cmd::Back, !self.filter.is_empty()),
            (Cmd::NewStory, true),
            (Cmd::Edit, self.current(snapshot).is_some()),
            (Cmd::Sprints, snapshot.can_change_sprints()),
        ]
        .into_iter()
        .filter_map(|(cmd, works)| works.then_some(cmd))
        .collect()
    }

    fn select(&mut self, spot: &Spot, snapshot: &Snapshot) -> bool {
        let board = Board::new(snapshot, &self.filter);
        let cursor = self.cursor.borrow().settled(&board);
        let selected = match spot {
            Spot::Item(ItemRef::Story(key)) => cursor.on(&board, key),
            Spot::Column(id) => board.find(id).map(|index| cursor.in_column(&board, index)),
            _ => None,
        };
        let Some(selected) = selected else {
            return false;
        };
        self.cursor.replace(selected);
        self.unfiltered.take();
        true
    }

    /// Cards have several lines, so it goes by one card.
    fn wheel(&mut self, pane: &Pane, lines: isize, snapshot: &Snapshot) {
        let board = Board::new(snapshot, &self.filter);
        let cursor = self.cursor.borrow().settled(&board);
        if let Pane::Column(id) = pane
            && let Some(index) = board.find(id)
        {
            // The cursor is in the hand of the user as long as they hold a card.
            let has_cursor = index == cursor.column && self.held.borrow().is_none();
            self.scroll.turn_wheel(index, lines.signum(), has_cursor);
        }
    }

    /// Finds the first match on the way, and returns to the card from before
    /// when the filter is cleared.
    fn set_filter(&mut self, filter: &str) {
        let current = self.cursor.borrow().clone();
        let start = self.unfiltered.take().unwrap_or(current);
        self.filter = clean(filter).trim().to_string();
        let is_filtered = !self.filter.is_empty();
        self.unfiltered.replace(is_filtered.then(|| start.clone()));
        self.cursor.replace(start.seeking(is_filtered));
    }

    fn current(&self, snapshot: &Snapshot) -> Option<ItemRef> {
        let board = Board::new(snapshot, &self.filter);
        let cursor = self.cursor.borrow().settled(&board);
        cursor.story.map(ItemRef::Story)
    }

    fn ways(&self, cmd: Cmd, snapshot: &Snapshot) -> Vec<Way> {
        if cmd != Cmd::Status {
            return Vec::new();
        }
        let board = Board::new(snapshot, &self.filter);
        let cursor = self.cursor.borrow().settled(&board);
        if refused(snapshot, &cursor).is_some() {
            return Vec::new();
        }
        ways_from(&board, Some(cursor.column), cursor.story.as_ref())
    }

    fn drags(&self) -> Option<&dyn Drags> {
        Some(self)
    }

    fn says_not_connected(&self, s: &Snapshot) -> bool {
        has_nothing(s) && no_stories(s).is_some()
    }

    fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}

impl BoardScreen {
    /// What to say if there is no board to draw.
    fn instead_of(&self, board: &Board, s: &Snapshot) -> Option<String> {
        if has_nothing(s) {
            let why = no_stories(s).or_else(|| before_jira(s).map(String::from));
            if why.is_some() {
                return why;
            }
        }
        if s.board.has_sprints() && !s.sprints.iter().any(|sprint| sprint.active) {
            return Some(no_active_sprint(s.service).into());
        }
        if board.columns.is_empty() {
            return Some("This board has no columns.".into());
        }
        if !board.has_no_cards() {
            return None;
        }
        if self.filter.is_empty() {
            return empty_sprint(s);
        }
        Some(nothing_matches(&self.filter))
    }
}

/// What to say if all that is left to do is outside of the sprint. Empty columns alone would
/// look as if there was nothing.
fn empty_sprint(s: &Snapshot) -> Option<String> {
    let mut active = s.sprints.iter().filter(|sprint| sprint.active);
    let sprint = active.next()?;
    if s.stories.is_empty() {
        return None;
    }
    let has_several = active.next().is_some();
    let name = clean(&sprint.name);
    // It can look empty only because something wasn't read.
    let what = match (s.has_trouble(), has_several) {
        (true, true) => "Nothing to show of the active sprints".into(),
        (true, false) => format!("Nothing to show of {name}"),
        (false, true) => "Each active sprint is empty".into(),
        (false, false) => format!("{name} is empty"),
    };
    Some(format!("{what}. Everything else is in :backlog."))
}

fn has_nothing(s: &Snapshot) -> bool {
    s.sprints.is_empty() && s.stories.is_empty()
}

/// Why Jira would not let the card move.
fn refused(s: &Snapshot, cursor: &Cursor) -> Option<String> {
    denied(s, Right::Move, cursor.story.as_slice())
}

/// The other columns that a story can go to.
fn ways_from(board: &Board, own: Option<usize>, story: Option<&StoryKey>) -> Vec<Way> {
    let way = |to: usize| {
        let label = board.label(to);
        Some(Way {
            name: label.clone(),
            label,
            action: move_card(board, story, Some(to))?,
        })
    };
    let others = (0..board.columns.len()).filter(|index| Some(*index) != own);
    others.filter_map(way).collect()
}

/// The same for any story, whether the board shows it or not. The error says why it can go
/// nowhere.
pub fn ways_of(key: &StoryKey, s: &Snapshot) -> Result<Vec<Way>, String> {
    if let Some(why) = denied(s, Right::Move, std::slice::from_ref(key)) {
        return Err(why);
    }
    let board = Board::new(s, "");
    let story = s.stories.iter().find(|story| story.key == *key);
    let own = story.and_then(|story| column_of(story, s));
    let ways = ways_from(&board, own, Some(key));
    if !ways.is_empty() {
        return Ok(ways);
    }
    let has_others = board.columns.len() > 1;
    Err(if has_others { NO_WAY } else { NO_OTHER }.into())
}

/// Why the card does not move.
fn stuck(cmd: Cmd, cursor: &Cursor, board: &Board) -> &'static str {
    match cmd {
        _ if cursor.story.is_none() => "There is no card here.",
        Cmd::Status if board.columns.len() > 1 => NO_WAY,
        Cmd::Status => NO_OTHER,
        Cmd::CardLeft => "There is no column to the left.",
        _ => "There is no column to the right.",
    }
}

fn move_card(board: &Board, story: Option<&StoryKey>, to: Option<usize>) -> Option<Action> {
    let to = board.columns.get(to?)?.target?;
    Some(Action::move_story(story?.clone(), to.clone()))
}

#[cfg(test)]
mod tests;
