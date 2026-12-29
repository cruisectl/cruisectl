//! A card that is dropped on a column goes there, as with its key.

use std::ops::Range;

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;

use super::columns::Board;
use super::{BoardScreen, move_card};
use crate::domain::{Action, ItemRef, Right, Snapshot, StoryKey};
use crate::ui::hits::{Hits, Pane, Spot, Target};
use crate::ui::screens::View;
use crate::ui::screens::dragging::{
    Drags, Drift, Held, Landing, draw_label, edge, mark_line, mark_origin,
};
use crate::ui::screens::words::denied;
use crate::ui::text::clean;

const NOWHERE: &str = "Drop it on a column. Esc cancels.";

/// What the last frame showed, as far as it matters for a drop.
#[derive(Default)]
pub(super) struct Shown {
    /// The free row below the name of each column, or what stands for one out of view.
    pub rules: Vec<(usize, Rect)>,
    pub columns: Vec<ShownColumn>,
    /// Where the columns are, or only their names in a small window, and whether there are
    /// more on the left and on the right.
    pub sides: (Rect, (bool, bool)),
}

pub(super) struct ShownColumn {
    pub index: usize,
    /// All below its name.
    pub area: Rect,
    /// How many cards it has.
    pub count: usize,
    /// Those in view, and their places.
    pub visible: Range<usize>,
    pub cards: Vec<Rect>,
}

impl ShownColumn {
    fn is_cut(&self) -> (bool, bool) {
        (self.visible.start > 0, self.visible.end < self.count)
    }
}

impl Shown {
    fn column(&self, index: usize) -> Option<&ShownColumn> {
        self.columns.iter().find(|column| column.index == index)
    }

    /// The place of a card, if it is in view.
    fn card(&self, place: Option<(usize, usize)>) -> Option<Rect> {
        let (column, row) = place?;
        let column = self.column(column)?;
        let at = row.checked_sub(column.visible.start)?;
        column.cards.get(at).copied()
    }

    /// The free row before the card that would be behind the one in hand, and where to look
    /// if that isn't in view. Without a row, it is the one below the name of the column.
    fn gap(&self, to: usize, row: Option<usize>) -> Option<(Rect, Option<&'static str>)> {
        let rule = self.rules.iter().find(|(index, _)| *index == to)?.1;
        let Some((column, row)) = self.column(to).zip(row) else {
            return Some((rule, None));
        };
        if row < column.visible.start {
            return Some((rule, Some("further up")));
        }
        let last = column.area.rows().next_back()?;
        let Some(before) = row.checked_sub(column.visible.start + 1) else {
            return Some((rule, None));
        };
        let free = column.cards.get(before).map(|card| Rect {
            y: card.bottom(),
            ..last
        });
        // Behind the last row there is none, and that row may say how many cards are below.
        let is_all = column.visible.end == column.count;
        let is_free = |row: &Rect| row.y < last.y || (is_all && row.y == last.y);
        Some(match free.filter(is_free) {
            Some(row) => (row, None),
            None => (last, Some("further down")),
        })
    }

    /// Makes the lines at both sides of a column thick.
    fn mark_sides(&self, frame: &mut Frame, to: usize, style: Style) {
        let (area, _) = self.sides;
        let Some(column) = self.column(to) else {
            return;
        };
        let sides = [column.area.x.checked_sub(2), Some(column.area.right() + 1)];
        for x in sides.into_iter().flatten() {
            for y in area.top()..area.bottom() {
                let cell = frame.buffer_mut().cell_mut((x, y));
                if let Some(cell) = cell.filter(|cell| cell.symbol() == "│") {
                    cell.set_symbol("┃").set_style(style);
                }
            }
        }
    }

    /// What to scroll with the pointer at an edge.
    fn drift(&self, at: Position, board: &Board) -> Option<Drift> {
        let (area, (is_cut_left, is_cut_right)) = self.sides;
        if (area.top()..area.bottom()).contains(&at.y) {
            if is_cut_left && at.x <= area.x {
                return Some(Drift::Columns(-1));
            }
            if is_cut_right && at.x + 1 >= area.right() {
                return Some(Drift::Columns(1));
            }
        }
        let mut columns = self.columns.iter();
        let column = columns.find(|x| (x.area.left()..x.area.right()).contains(&at.x))?;
        // The board may have changed since then.
        let id = (column.index < board.columns.len()).then(|| board.id(column.index))?;
        let rows = edge(at.y, column.area, column.is_cut())?;
        Some(Drift::Rows(Pane::Column(id), rows))
    }
}

impl Drags for BoardScreen {
    fn hold(&self, held: Option<Held>) {
        self.held.replace(held);
    }

    fn has(&self, key: &StoryKey, s: &Snapshot) -> bool {
        let board = Board::new(s, &self.filter);
        self.instead_of(&board, s).is_none() && board.place_of(key).is_some()
    }

    fn landing(&self, held: &Held, hits: &Hits, s: &Snapshot) -> Landing {
        let board = Board::new(s, &self.filter);
        let from = board.place_of(&held.key);
        let to = column_at(&board, held.at, hits);
        let (Some((from, _)), Some(to)) = (from, to) else {
            return Landing::Nothing(NOWHERE.into());
        };
        let name = clean(board.columns[to].name);
        if from == to {
            return Landing::Nothing(format!("It's in {name} already."));
        }
        if let Some(why) = denied(s, Right::Move, std::slice::from_ref(&held.key)) {
            return Landing::Refused(why);
        }
        match move_card(&board, Some(&held.key), Some(to)) {
            Some(action) => {
                let story = clean(&held.key.0);
                Landing::Sends(action, format!("{story} goes to {name}."))
            }
            None => Landing::Refused(format!("No card can go to {name}.")),
        }
    }

    /// As after a key: the cursor stays on the card once the filter is cleared.
    fn on_drop(&self, _: &Action, _: &Snapshot) {
        self.unfiltered.take();
    }

    fn pull(&self, held: &Held, s: &Snapshot) -> Option<Drift> {
        let board = Board::new(s, &self.filter);
        self.shown.borrow().drift(held.at, &board)
    }

    fn turn_columns(&self, step: isize) {
        self.scroll.turn_columns(step);
    }
}

impl BoardScreen {
    /// Call this once everything else is drawn.
    pub(super) fn mark_target(&self, frame: &mut Frame, area: Rect, view: &View, board: &Board) {
        let held = self.held.borrow();
        let Some(held) = held.as_ref() else {
            return;
        };
        let shown = self.shown.borrow();
        if let Some(place) = shown.card(board.place_of(&held.key)) {
            mark_origin(frame, place, view.theme);
        }
        let landing = self.landing(held, view.hits, view.snapshot);
        let to = column_at(board, held.at, view.hits);
        let taken = landing.mark().zip(to).and_then(|(goes, to)| {
            if goes {
                shown.mark_sides(frame, to, view.theme.here());
            }
            let mut stories = view.snapshot.stories.iter();
            let story = stories.find(|story| story.key == held.key);
            let row = story.filter(|_| goes);
            let row = row.map(|story| board.columns[to].row_for(story));
            let (line, further) = shown.gap(to, row)?;
            mark_line(frame, line, goes, further, view.theme);
            Some(line.y)
        });
        draw_label(frame, area, (held, &landing), taken, view.theme);
    }
}

/// The column that has this place, or that the hint there leads to.
fn column_at(board: &Board, at: Position, hits: &Hits) -> Option<usize> {
    let Target::Spot(spot) = hits.at(at)?.target else {
        return None;
    };
    let spot = match spot {
        Spot::Near(spot) => *spot,
        spot => spot,
    };
    match spot {
        Spot::Column(id) => board.find(&id),
        Spot::Item(ItemRef::Story(key)) => board.place_of(&key).map(|(column, _)| column),
        _ => None,
    }
}
