//! Draws the columns with their names, cards and what is hidden.

use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Range;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::card;
use super::columns::{Board, Column};
use super::cursor::Cursor;
use super::dragging::{Shown, ShownColumn};
use super::facts::Facts;
use super::window::window;
use crate::domain::{BoardKind, ItemRef, StoryKey};
use crate::ui::hits::{Pane, Spot, Target};
use crate::ui::screens::View;
use crate::ui::signs::{self, LOOK};
use crate::ui::text::{clean, fit, width};
use crate::ui::unsaved::{is_saving, key_text};

const WITH_BACKLOG: &str = "Stories of a backlog may be in these columns too.";

/// The room in a window of 100 columns. With less there is one column.
const SIDE_BY_SIDE: u16 = 98;
const LEAST_COLUMN_WIDTH: u16 = 22;
/// With a line in its middle.
const COLUMN_GAP: u16 = 3;
const NAME_GAP: usize = 1;
/// Around the name of each column. Those of the one with the cursor can be seen, so that
/// nothing moves with it.
const BRACKETS: usize = 2;
const CARD_GAP: usize = 1;
/// The cursor and the space after it.
const CURSOR_WIDTH: u16 = 2;

/// What was visible in the last frame, so that the view stays calm.
#[derive(Default)]
pub(super) struct Scroll {
    first_column: Cell<usize>,
    /// The first visible card of each column.
    first_cards: RefCell<Vec<usize>>,
    /// The first visible card in the column with the cursor, and how many there are.
    page: Cell<(usize, usize)>,
    /// Whether there would be room for the card above the first visible one together with it.
    joins_above: Cell<bool>,
    /// Whether the wheel was turned over the column with the cursor, and the
    /// row that the cursor went to so that it stays in view.
    is_turned: Cell<bool>,
    dragged: Cell<Option<usize>>,
    /// Whether the next frame puts the card with the cursor in the middle.
    centers: Cell<bool>,
}

impl Scroll {
    pub fn half_page(&self) -> usize {
        (self.page.get().1 / 2).max(1)
    }

    /// Turns the page of this column with so many cards. Returns the row for the cursor: the
    /// last visible card is the first one of the next page, and the other way round.
    pub fn turn_page(&self, column: usize, count: usize, is_down: bool) -> usize {
        let (first, visible) = self.page.get();
        let end = first + visible;
        let (top, row) = if is_down {
            if end >= count {
                return count;
            }
            let row = (end.saturating_sub(1)).max(first + 1);
            (row, row)
        } else {
            let row = first.saturating_sub(usize::from(!self.joins_above.get()));
            // The drawing goes down until the card is in view, so it comes to stand at the end.
            (0, row)
        };
        self.set_first_card(column, top);
        // For the next page, if that is turned before anything is drawn.
        let first = if is_down {
            row
        } else {
            (row + 1).saturating_sub(visible)
        };
        self.page.set((first, visible));
        row
    }

    /// Keeps what the column with the cursor shows.
    fn set_page(&self, visible: &Range<usize>, size: impl Fn(usize) -> usize, height: usize) {
        let first = visible.start;
        self.page.set((first, visible.len()));
        let above = first.checked_sub(1);
        // The last row says how many are hidden.
        let joins = above.is_some_and(|above| size(above) + CARD_GAP + size(first) < height);
        self.joins_above.set(joins);
    }

    /// Whether the column with the cursor had room for all of its cards.
    pub fn shows_all(&self, board: &Board, column: usize) -> bool {
        let column = board.columns.get(column);
        column.is_none_or(|column| column.cards.len() <= self.page.get().1)
    }

    pub fn center(&self) {
        self.centers.set(true);
    }

    /// Scrolls by one card with the next frame.
    pub fn turn_wheel(&self, column: usize, step: isize, has_cursor: bool) {
        let first = self.first_card(column).saturating_add_signed(step);
        self.set_first_card(column, first);
        self.is_turned.set(self.is_turned.get() || has_cursor);
    }

    /// Brings another column into view with the next frame, unless the cursor needs its own.
    pub fn turn_columns(&self, step: isize) {
        let first = self.first_column.get().saturating_add_signed(step);
        self.first_column.set(first);
    }

    pub fn take_dragged(&self) -> Option<usize> {
        self.dragged.take()
    }

    /// The row of the cursor among the visible ones.
    fn drag(&self, row: usize, visible: &Range<usize>) -> usize {
        let last = visible.end.saturating_sub(1).max(visible.start);
        let dragged = row.clamp(visible.start, last);
        self.dragged.set(Some(dragged));
        dragged
    }

    fn first_card(&self, column: usize) -> usize {
        self.first_cards.borrow().get(column).copied().unwrap_or(0)
    }

    fn set_first_card(&self, column: usize, card: usize) {
        let mut cards = self.first_cards.borrow_mut();
        if cards.len() <= column {
            cards.resize(column + 1, 0);
        }
        cards[column] = card;
    }
}

pub(super) struct Painter<'a> {
    pub view: &'a View<'a>,
    pub board: &'a Board<'a>,
    /// Settled on this board.
    pub cursor: &'a Cursor,
    pub filter: &'a str,
    pub scroll: &'a Scroll,
    pub facts: Facts<'a>,
    /// Whether the mouse holds a card. Then there is no cursor, and nothing has to come into
    /// view for it.
    pub is_holding: bool,
    /// Filled by drawing.
    pub shown: RefCell<Shown>,
}

impl Painter<'_> {
    pub fn draw(&self, frame: &mut Frame, mut area: Rect) {
        if !self.filter.is_empty() {
            let text = fit(&format!("Filter: {}", self.filter), usize::from(area.width));
            let line = styled(text, self.view.theme.warning());
            frame.render_widget(line, take_top(&mut area));
        }
        if self.view.snapshot.board == BoardKind::Unclear {
            let line = styled(WITH_BACKLOG, self.view.theme.dim());
            frame.render_widget(line, take_top(&mut area));
        }
        if area.width < SIDE_BY_SIDE {
            self.names(frame, &mut area);
            self.cards(frame, area, self.cursor.column);
        } else {
            self.columns(frame, area);
        }
    }

    /// As many columns beside each other as fit.
    fn columns(&self, frame: &mut Frame, mut area: Rect) {
        let fitting = (area.width + COLUMN_GAP) / (LEAST_COLUMN_WIDTH + COLUMN_GAP);
        let visible = self.visible_columns(|_| 1, 0, usize::from(fitting));
        self.hidden_columns(frame, &mut area, &visible);
        self.note_sides(area, &visible);
        let places = Layout::horizontal(vec![Constraint::Fill(1); visible.len()])
            .spacing(COLUMN_GAP)
            .split(area);
        for (index, place) in visible.zip(places.iter()) {
            let mut place = *place;
            if place.x > area.x {
                self.line_before(frame, place);
            }
            self.view
                .hits
                .add(place, Target::Spot(Spot::Column(self.board.id(index))));
            self.heading(frame, &mut place, index);
            self.cards(frame, place, index);
        }
    }

    /// The line between a column and the one before.
    fn line_before(&self, frame: &mut Frame, column: Rect) {
        let place = Rect {
            x: column.x - COLUMN_GAP / 2 - 1,
            width: 1,
            ..column
        };
        for row in place.rows() {
            frame.render_widget(styled("│", self.view.theme.line()), row);
        }
    }

    fn visible_columns(
        &self,
        size: impl Fn(usize) -> usize,
        gap: usize,
        room: usize,
    ) -> Range<usize> {
        let first = self.scroll.first_column.get();
        let count = self.board.columns.len();
        let cursor = (!self.is_holding).then_some(self.cursor.column);
        let visible = window(count, size, gap, room, first, cursor);
        self.scroll.first_column.set(visible.start);
        visible
    }

    /// The names of all columns in one line, above the only visible one.
    fn names(&self, frame: &mut Frame, area: &mut Rect) {
        let room = usize::from(area.width);
        let label = |column: &Column| {
            let count = format!(" {}", self.count(column));
            let room = room.saturating_sub(width(&count) + BRACKETS);
            let name = fit(&clean(column.name), room);
            [name, count]
        };
        let labels: Vec<_> = self.board.columns.iter().map(label).collect();
        let size = |[name, count]: &[String; 2]| width(name) + width(count) + BRACKETS;
        let sizes: Vec<usize> = labels.iter().map(size).collect();
        let visible = self.visible_columns(|index| sizes[index], NAME_GAP, room);
        self.hidden_columns(frame, area, &visible);
        self.note_sides(Rect { height: 2, ..*area }, &visible);

        let mut names = Vec::new();
        let parts = visible.clone().flat_map(|index| {
            let column = Target::Spot(Spot::Column(self.board.id(index)));
            [(sizes[index], Some(column)), (NAME_GAP, None)]
        });
        let parts: Vec<_> = parts.collect();
        for row in area.rows().take(2) {
            self.view.hits.add_row(row, parts.clone());
        }
        let mut place = Rect {
            y: area.y + 1,
            ..*area
        };
        for index in visible {
            place.width = cells(sizes[index]);
            self.add_rule(index, place.intersection(*area));
            place.x += place.width + cells(NAME_GAP);
            let [name, count] = labels[index].clone();
            names.extend(self.label(index, name, count));
            names.push(Span::raw(" ".repeat(NAME_GAP)));
        }
        frame.render_widget(Line::from(names), take_top(area));
        take_top(area);
    }

    /// The name and the count, in brackets at the cursor.
    fn label(&self, index: usize, name: String, count: String) -> [Span<'static>; 4] {
        let theme = self.view.theme;
        let has_cursor = index == self.cursor.column;
        let (brackets, style) = if has_cursor {
            (["[", "]"], theme.here())
        } else {
            ([" ", " "], Style::new())
        };
        let [before, after] = brackets.map(|bracket| Span::styled(bracket, style));
        let count = Span::styled(count, self.count_style(index));
        [before, Span::styled(name, style), count, after]
    }

    /// The name of a column with an empty row below.
    fn heading(&self, frame: &mut Frame, area: &mut Rect, index: usize) {
        let column = &self.board.columns[index];
        let [name, rule] = [take_top(area), take_top(area)];
        let count = format!(" {}", self.count(column));
        let room = usize::from(name.width).saturating_sub(width(&count) + BRACKETS);
        let text = fit(&clean(column.name), room);
        frame.render_widget(Line::from_iter(self.label(index, text, count)), name);
        self.add_rule(index, rule);
    }

    fn add_rule(&self, index: usize, rule: Rect) {
        self.shown.borrow_mut().rules.push((index, rule));
    }

    /// Where the columns or their names are, and whether there are more at each side.
    fn note_sides(&self, area: Rect, visible: &Range<usize>) {
        let is_cut = (visible.start > 0, visible.end < self.board.columns.len());
        self.shown.borrow_mut().sides = (area, is_cut);
    }

    /// Such as `3`, `3/4` with a limit, or `! 5/4` beyond it.
    fn count(&self, column: &Column) -> String {
        let of = |found: usize| match self.filter {
            "" => String::new(),
            _ => format!("{found} of "),
        };
        let shown = of(column.found);
        let counted = column.counted;
        match (column.missed(), column.limits.most) {
            (Some(least), _) => format!("{LOOK} {shown}{counted} (min {least})"),
            (None, Some(most)) => {
                let text = format!("{shown}{counted}/{most}");
                if column.is_over() {
                    format!("{LOOK} {text}")
                } else {
                    text
                }
            }
            (None, None) => format!("{}{}", of(column.cards.len()), column.total),
        }
    }

    fn count_style(&self, index: usize) -> Style {
        let column = &self.board.columns[index];
        if column.is_over() || column.missed().is_some() {
            self.view.theme.warning()
        } else {
            self.view.theme.dim()
        }
    }

    /// Takes a line only if there is something to say.
    fn hidden_columns(&self, frame: &mut Frame, area: &mut Rect, visible: &Range<usize>) {
        let (left, right) = (visible.start, self.board.columns.len() - visible.end);
        if left + right == 0 {
            return;
        }
        let more = |count| match count {
            1 => "1 more column".to_string(),
            _ => format!("{count} more columns"),
        };
        let dim = self.view.theme.dim();
        let line = take_top(area);
        if left > 0 {
            let text = format!("← {}", more(left));
            let next = Spot::Column(self.board.id(visible.start - 1)).near();
            let part = (width(&text), Some(Target::Spot(next)));
            self.view.hits.add_row(line, [part]);
            let hint = Rect {
                width: cells(width(&text)),
                ..line
            };
            self.add_rule(visible.start - 1, hint);
            frame.render_widget(styled(text, dim), line);
        }
        if right > 0 {
            let text = format!("{} →", more(right));
            let next = Spot::Column(self.board.id(visible.end)).near();
            let before = usize::from(line.width).saturating_sub(width(&text));
            let part = (width(&text), Some(Target::Spot(next)));
            self.view.hits.add_row(line, [(before, None), part]);
            let hint = Rect {
                x: line.x + cells(before),
                width: line.width - cells(before),
                ..line
            };
            self.add_rule(visible.end, hint);
            frame.render_widget(styled(text, dim).right_aligned(), line);
        }
    }

    fn cards(&self, frame: &mut Frame, area: Rect, index: usize) {
        let column = &self.board.columns[index];
        let id = self.board.id(index);
        self.view
            .hits
            .add(area, Target::Pane(Pane::Column(id.clone())));
        self.view.hits.add(area, Target::Spot(Spot::Column(id)));
        if column.total == 0 {
            let text = styled(" No cards", self.view.theme.dim());
            frame.render_widget(text, area);
        }
        let has_cursor = index == self.cursor.column && !self.is_holding;
        let mut row = has_cursor.then_some(self.cursor.row);
        let is_turned = row.is_some() && self.scroll.is_turned.take();
        let room = usize::from(area.width.saturating_sub(CURSOR_WIDTH));
        let count = column.cards.len();
        // Only cards near the visible ones are made.
        let cards: Vec<OnceCell<Vec<Line>>> = vec![OnceCell::new(); count];
        let card = |index: usize| {
            cards[index].get_or_init(|| {
                let story = column.cards[index];
                let snapshot = self.view.snapshot;
                let is_pending = is_saving(&story.key, snapshot);
                let is_pending = is_pending || snapshot.pending.contains(&story.key);
                let key = key_text(&story.key, snapshot);
                card::lines(story, key, is_pending, &self.facts, self.view.theme, room)
            })
        };
        let size = |index| card(index).len();
        let height = usize::from(area.height);
        let mut first = self.scroll.first_card(index);
        if let Some(row) = row
            && self.scroll.centers.take()
        {
            first = first_around(row, size, height);
        }
        let all = window(count, size, CARD_GAP, height, 0, None);
        let visible = if all.len() == count {
            all
        } else {
            // The last row says how many are hidden.
            let wanted = row.filter(|_| !is_turned);
            window(
                count,
                size,
                CARD_GAP,
                height.saturating_sub(1),
                first,
                wanted,
            )
        };
        if let Some(row) = row.as_mut().filter(|_| is_turned) {
            *row = self.scroll.drag(*row, &visible);
        }
        self.scroll.set_first_card(index, visible.start);
        if row.is_some() {
            self.scroll.set_page(&visible, size, height);
        }
        self.hidden_cards(frame, area, &visible, column);
        // A single card can be taller than the column.
        let has_count = visible.len() < count;
        let room = Rect {
            height: area.height.saturating_sub(u16::from(has_count)),
            ..area
        };
        let mut shown = ShownColumn {
            index,
            area,
            count,
            visible: visible.clone(),
            cards: Vec::new(),
        };
        let mut y = area.y;
        for index in visible {
            let lines = card(index);
            let height = cells(lines.len());
            let place = Rect { y, height, ..area }.intersection(room);
            self.view.hits.add(place, on_card(&column.cards[index].key));
            if row == Some(index) {
                self.view.hits.choose(place);
            }
            self.card(frame, place, lines, row == Some(index));
            shown.cards.push(place);
            y += height + cells(CARD_GAP);
        }
        self.shown.borrow_mut().columns.push(shown);
    }

    fn card(&self, frame: &mut Frame, area: Rect, lines: &[Line], has_cursor: bool) {
        let theme = self.view.theme;
        if has_cursor {
            frame.render_widget(styled(signs::CURSOR, theme.here()), area);
        }
        for (row, line) in area.rows().zip(lines) {
            let mut text = row;
            text.x += CURSOR_WIDTH;
            text.width = text.width.saturating_sub(CURSOR_WIDTH);
            let mut line = line.clone();
            if has_cursor {
                for span in &mut line.spans {
                    span.style = theme.chosen(line.style.patch(span.style));
                }
            }
            frame.render_widget(line, text);
        }
    }

    /// Says how many there are, and leads to the nearest one of them.
    fn hidden_cards(&self, frame: &mut Frame, area: Rect, visible: &Range<usize>, column: &Column) {
        let (above, below) = (visible.start, column.cards.len() - visible.end);
        let near = |index: usize| {
            let story = ItemRef::Story(column.cards[index].key.clone());
            Target::Spot(Spot::Item(story).near())
        };
        let Some(row) = area.rows().next_back() else {
            return;
        };
        let (hits, dim) = (self.view.hits, self.view.theme.dim());
        // Each has its own side, so that neither comes to lie under a pointer
        // that was on the other one.
        if below > 0 {
            let text = format!("↓ {below} below");
            let before = usize::from(row.width).saturating_sub(width(&text));
            let part = (width(&text), Some(near(visible.end)));
            hits.add_row(row, [(before, None), part]);
            frame.render_widget(styled(text, dim).right_aligned(), row);
        }
        if above > 0 {
            let text = format!("↑ {above} above");
            hits.add_row(row, [(width(&text), Some(near(above - 1)))]);
            frame.render_widget(styled(text, dim), row);
        }
    }
}

/// The first card to show for this one to be in the middle.
fn first_around(row: usize, size: impl Fn(usize) -> usize, height: usize) -> usize {
    let mut above = height.saturating_sub(size(row)) / 2;
    let fitting = (0..row).rev().take_while(|index| {
        let needed = size(*index) + CARD_GAP;
        let fits = needed <= above;
        above = above.saturating_sub(needed);
        fits
    });
    row - fitting.count()
}

fn on_card(key: &StoryKey) -> Target {
    Target::item(ItemRef::Story(key.clone()))
}

/// A line that styles only its text. `Line::styled` would style the whole area.
fn styled(text: impl Into<Cow<'static, str>>, style: Style) -> Line<'static> {
    Line::from(Span::styled(text, style))
}

/// Cuts the first row off the area.
fn take_top(area: &mut Rect) -> Rect {
    let [top, rest] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(*area);
    *area = rest;
    top
}

fn cells(count: usize) -> u16 {
    u16::try_from(count).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests;
