//! The place in a text: a cursor on one of its rows, and the rows around it.

use crate::ui::signs::CURSOR;
use std::cell::Cell;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::doc::{About, Doc};
use super::search::Match;
use crate::ui::Cmd;
use crate::ui::hits::{Hits, RowId, Target};

/// A row, described so that it is found again when rows come and go above.
#[derive(Debug, Clone, Default)]
struct Place {
    part: String,
    /// Rows from the start of the part.
    offset: usize,
    /// The row, in case the part is gone.
    index: usize,
    /// The line of code, and how many rows below it. Comments that come between the code
    /// must not move the cursor to another line.
    line: Option<(About, usize)>,
}

impl Place {
    /// The row of the same line of code, if it isn't where it was.
    fn moved(&self, doc: &Doc, start: usize) -> Option<usize> {
        let (line, below) = self.line?;
        let is_same = |row: usize| doc.rows.get(row).is_some_and(|x| x.about == Some(line));
        let was = start + self.offset;
        let is_there = is_same(was) && was.checked_sub(below).is_some_and(is_same);
        if is_there && !was.checked_sub(below + 1).is_some_and(is_same) {
            return None;
        }
        let rows = (start..doc.rows.len()).take_while(|row| doc.rows[*row].part == self.part);
        let first = rows.into_iter().find(|row| is_same(*row))?;
        (first..=first + below)
            .take_while(|row| is_same(*row))
            .last()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Pager {
    /// `None` is the start, or the end of a text that is followed.
    place: Option<Place>,
    /// The cursor's distance from the top of the window.
    row: Cell<usize>,
    height: Cell<usize>,
}

impl Pager {
    /// With the cursor at the start of a part.
    pub fn at_part(part: String) -> Self {
        let place = Place {
            part,
            ..Place::default()
        };
        Self {
            place: Some(place),
            ..Self::default()
        }
    }

    /// The same with so many rows above it.
    pub fn below(self, rows: usize) -> Self {
        self.row.set(rows);
        self
    }

    /// The row with the cursor.
    pub fn index(&self, doc: &Doc) -> usize {
        let last = doc.rows.len().saturating_sub(1);
        let Some(place) = &self.place else {
            return if doc.follows { last } else { 0 };
        };
        let Some(start) = doc.start(&place.part) else {
            return doc.without(&place.part, place.index);
        };
        if let Some(row) = place.moved(doc, start) {
            return row;
        }
        let is_in_part = |index: &usize| {
            let row = doc.rows.get(*index);
            row.is_some_and(|row| row.part == place.part)
        };
        // Most parts are as long as before, so nothing has to be counted.
        let at = Some(start + place.offset).filter(is_in_part);
        at.unwrap_or_else(|| {
            (start..doc.rows.len())
                .take_while(is_in_part)
                .last()
                .unwrap_or(start)
        })
    }

    /// Whether the command would scroll a text that is in view as a whole.
    pub fn has_nothing_for(&self, cmd: Cmd, doc: &Doc) -> bool {
        let only_scrolls = matches!(cmd, Cmd::ScrollDown | Cmd::ScrollUp | Cmd::Center);
        only_scrolls && doc.rows.len() <= self.height.get()
    }

    /// Moves the cursor if the command is one for moving.
    pub fn on_cmd(&mut self, cmd: Cmd, doc: &Doc) {
        let index = self.index(doc);
        let last = doc.rows.len().saturating_sub(1);
        let half = (self.height.get() / 2).max(1);
        // Two rows stay in view, as in Vim.
        let page = self.height.get().saturating_sub(2).max(1);
        let row = self.row.get();
        match cmd {
            // Further down there is only what comes next.
            Cmd::MoveDown | Cmd::HalfDown | Cmd::PageDown | Cmd::Center
                if doc.follows && index == last =>
            {
                self.place = None;
            }
            Cmd::MoveDown => self.set(doc, index + 1, row + 1),
            Cmd::MoveUp => self.set(doc, index.saturating_sub(1), row.saturating_sub(1)),
            // The window moves along with the cursor.
            Cmd::HalfDown => self.set(doc, index + half, row),
            Cmd::HalfUp => self.set(doc, index.saturating_sub(half), row),
            Cmd::PageDown => self.set(doc, index + page, row),
            Cmd::PageUp => self.set(doc, index.saturating_sub(page), row),
            Cmd::ScrollDown => self.wheel(doc, 1),
            Cmd::ScrollUp => self.wheel(doc, -1),
            Cmd::NextBlock if doc.next_block(index) == last => self.on_cmd(Cmd::Bottom, doc),
            Cmd::NextBlock => self.jump(doc, doc.next_block(index)),
            Cmd::PreviousBlock => self.jump(doc, doc.previous_block(index)),
            Cmd::Center => self.set(doc, index, self.height.get() / 2),
            Cmd::Top => self.set(doc, 0, 0),
            Cmd::Bottom if doc.follows => self.place = None,
            Cmd::Bottom => self.set(doc, last, last),
            _ => {}
        }
    }

    /// Puts the cursor on a visible row without moving the text.
    pub fn go_to(&mut self, doc: &Doc, index: usize) {
        let top = self.index(doc).saturating_sub(self.row.get());
        if doc.follows && index + 1 == doc.rows.len() {
            self.place = None;
        } else {
            self.set(doc, index, index.saturating_sub(top));
        }
    }

    /// Scrolls so many lines down, or up if negative. The cursor comes along
    /// only if it would leave the view.
    pub fn wheel(&mut self, doc: &Doc, lines: isize) {
        let height = self.height.get();
        let (index, end) = (self.index(doc), doc.rows.len().saturating_sub(height));
        let top = index.saturating_sub(self.row.get()).min(end);
        let target = top.saturating_add_signed(lines).min(end);
        if doc.follows && target == end && lines > 0 {
            self.place = None;
        } else if target != top {
            let last = target + height.saturating_sub(1);
            let index = index.clamp(target, last);
            self.set(doc, index, index - target);
        }
    }

    /// Makes visible rows and their links clickable. The area is that of
    /// [`draw`](Self::draw); `target` gets the row and the number of a link.
    pub fn place(
        hits: &Hits,
        area: Rect,
        doc: &Doc,
        (top, bottom): (usize, usize),
        target: impl Fn(RowId, Option<usize>) -> Target,
    ) {
        for (index, place) in (top..bottom).zip(area.rows()) {
            let (Some(id), Some(row)) = (doc.row_id(index), doc.rows.get(index)) else {
                continue;
            };
            hits.add(place, target(id.clone(), None));
            for (number, (columns, _)) in row.links.iter().enumerate() {
                // The cursor has the first column.
                let parts = [
                    (columns.start + 1, None),
                    (columns.len(), Some(target(id.clone(), Some(number)))),
                ];
                hits.add_row(place, parts);
            }
        }
    }

    /// Goes to a row and leaves room for what follows it.
    pub fn jump(&mut self, doc: &Doc, index: usize) {
        let height = self.height.get();
        let top = self.index(doc).saturating_sub(self.row.get());
        let row = index.checked_sub(top).filter(|row| *row < height * 2 / 3);
        self.set(doc, index, row.unwrap_or(height / 3));
    }

    fn set(&mut self, doc: &Doc, index: usize, row: usize) {
        let index = index.min(doc.rows.len().saturating_sub(1));
        let Some(part) = doc.rows.get(index).map(|row| row.part.clone()) else {
            return;
        };
        let start = doc.start(&part);
        let about = doc.rows[index].about;
        let line = about.filter(|about| matches!(about, About::Line { .. }));
        let line = line.map(|line| {
            let above = doc.rows[..index].iter().rev();
            let above = above.take_while(|row| row.about == Some(line));
            (line, above.count())
        });
        self.place = Some(Place {
            part,
            offset: index - start.unwrap_or(index),
            index,
            line,
        });
        self.row.set(row);
    }

    /// Draws the rows, with the cursor in the first column of the area if there
    /// is one. Returns which rows are visible.
    pub fn draw(
        &self,
        frame: &mut Frame,
        area: Rect,
        doc: &Doc,
        (has_cursor, matches): (bool, &[Match]),
    ) -> (usize, usize) {
        let index = self.index(doc);
        let height = usize::from(area.height);
        let top = self.scroll(doc, index, height);
        let text = Rect {
            x: area.x + 1,
            width: area.width.saturating_sub(1),
            ..area
        };
        let rows = doc.rows.iter().enumerate().skip(top).take(height);
        for (y, (number, row)) in (area.y..).zip(rows) {
            frame.render_widget(
                &row.line,
                Rect {
                    y,
                    height: 1,
                    ..text
                },
            );
            if has_cursor && number == index {
                let cursor = Line::styled(CURSOR, doc.theme.here());
                frame.render_widget(cursor, Rect::new(area.x, y, 1, 1));
            }
            let first = matches.partition_point(|found| found.row < number);
            let here = matches[first..].iter();
            for found in here.take_while(|found| found.row == number) {
                mark(
                    frame,
                    Rect {
                        y,
                        height: 1,
                        ..text
                    },
                    doc,
                    found,
                );
            }
        }
        (top, (top + height).min(doc.rows.len()))
    }

    /// The row of the area in which `draw` has put the cursor.
    pub fn cursor_in(&self, area: Rect) -> Rect {
        area.rows().nth(self.row.get()).unwrap_or_default()
    }

    /// The first visible row, so that the cursor stays where it was drawn.
    fn scroll(&self, doc: &Doc, index: usize, height: usize) -> usize {
        // A pane can be so small that nothing fits.
        let end = doc.rows.len().saturating_sub(height.max(1));
        let row = match self.place {
            Some(_) => self.row.get().min(height.saturating_sub(1)),
            None => index,
        };
        let top = index.saturating_sub(row).min(end);
        // Following a text keeps its last row at the bottom.
        let top = if height > 0 && index - top >= height {
            end
        } else {
            top
        };
        self.height.set(height);
        self.row.set(index.saturating_sub(top));
        top
    }
}

fn mark(frame: &mut Frame, row: Rect, doc: &Doc, found: &Match) {
    let columns = |number| u16::try_from(number).unwrap_or(u16::MAX);
    let (start, length) = found.columns(doc);
    let place = Rect {
        x: row.x.saturating_add(columns(start)),
        width: columns(length),
        ..row
    };
    let style = doc.theme.found();
    frame.buffer_mut().set_style(place.intersection(row), style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::Theme;

    /// Three paragraphs of nine rows, in a window of ten.
    fn text(follows: bool) -> (Pager, Doc) {
        let mut doc = Doc::new(20, Theme::default());
        let part = "row\n".repeat(9);
        doc.prose(0, &[&*part; 3].join("\n"));
        doc.follows = follows;
        let pager = Pager::default();
        pager.height.set(10);
        (pager, doc)
    }

    #[test]
    fn a_page_leaves_two_rows_in_view() {
        let (mut pager, doc) = text(false);
        pager.on_cmd(Cmd::PageDown, &doc);
        assert_eq!((pager.index(&doc), pager.row.get()), (8, 0));
        pager.on_cmd(Cmd::PageUp, &doc);
        assert_eq!(pager.index(&doc), 0);
    }

    #[test]
    fn braces_lead_to_the_empty_rows() {
        let (mut pager, doc) = text(false);
        let mut after = |cmd| {
            pager.on_cmd(cmd, &doc);
            pager.index(&doc)
        };
        assert_eq!(after(Cmd::NextBlock), 9);
        assert_eq!(after(Cmd::NextBlock), 19);
        assert_eq!(after(Cmd::NextBlock), 28);
        assert_eq!(after(Cmd::PreviousBlock), 19);
    }

    #[test]
    fn the_cursor_goes_to_the_middle() {
        let (mut pager, doc) = text(false);
        pager.on_cmd(Cmd::PageDown, &doc);
        pager.on_cmd(Cmd::Center, &doc);
        assert_eq!((pager.index(&doc), pager.row.get()), (8, 5));
    }

    /// Whoever is at the end of a text that grows wants to see what comes next.
    #[test]
    fn a_text_that_grows_is_followed_from_its_end_on() {
        for cmd in [Cmd::PageDown, Cmd::Center, Cmd::ScrollDown, Cmd::NextBlock] {
            let (mut pager, doc) = text(true);
            pager.on_cmd(cmd, &doc);
            assert!(pager.place.is_none(), "{cmd:?}");
        }
        let (mut pager, doc) = text(true);
        pager.on_cmd(Cmd::PreviousBlock, &doc);
        assert_eq!(pager.index(&doc), 19);
        pager.on_cmd(Cmd::NextBlock, &doc);
        assert!(pager.place.is_none());
    }

    #[test]
    fn only_a_text_that_is_cut_can_scroll() {
        let (pager, doc) = text(false);
        assert!(!pager.has_nothing_for(Cmd::ScrollDown, &doc));
        pager.height.set(29);
        assert!(pager.has_nothing_for(Cmd::ScrollDown, &doc));
        assert!(!pager.has_nothing_for(Cmd::PageDown, &doc));
    }
}
