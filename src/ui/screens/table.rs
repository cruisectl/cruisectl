//! Draws a list in groups, with aligned columns and one row per item.

mod cells;

use std::iter;
use std::ops::Range;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};

use cells::{pad_left, widths, wrapped};

use super::View;
use super::list::{Entry, ListState};
use crate::ui::hits::{Pane, Spot, Target};
use crate::ui::notices::nothing_matches;
use crate::ui::signs;
use crate::ui::text::{clean, fit, pad, width};
use crate::ui::theme::Theme;

/// Before each row. The sign of the cursor has its place there.
const INDENT: &str = "  ";
/// Before the line below a row, which starts a bit further in than the row.
const BELOW: &str = "    ";
/// Between a sign and the text that it belongs to.
const AFTER_SIGN: usize = 1;
/// From this width on, the columns stand further apart.
const ROOMY: u16 = 100;

/// The table keeps so many rows, however much stands below it about the chosen one.
pub const LEAST_ROWS_ABOVE_DETAILS: u16 = 6;
/// In the place of the rest, if what stands below the table has no room.
pub const TOO_SMALL_FOR_DETAILS: &str = "The window is too small for the rest.";

/// Entries under a heading.
pub struct Group<E> {
    pub name: String,
    /// What the heading says after the name.
    pub note: String,
    pub entries: Vec<E>,
    /// The line to show without entries.
    pub empty: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Column {
    /// The first one, for how the row stands. If it is selected, that sign takes the place.
    Sign,
    /// The key of a story or another name that the user looks for.
    Name,
    Left,
    Right,
    /// On the left, and cut before all others.
    Title,
    /// On the left: why the row is there. It is whole as long as the titles keep some room.
    Reason,
    /// On the left, and left out where there is little room.
    Extra,
}

impl Column {
    /// How far away the next one is, if others stand `usual` apart.
    fn gap(self, usual: usize) -> usize {
        match self {
            Column::Sign => AFTER_SIGN,
            _ => usual,
        }
    }
}

pub struct Table<'a, E: Entry> {
    pub list: &'a ListState<E::Id>,
    pub groups: &'a [Group<E>],
    pub columns: &'a [Column],
    /// The text to show when there are no entries at all, instead of the
    /// groups.
    pub empty: Option<&'a str>,
    /// Whether the row under the cursor shows its full text on several lines.
    pub wraps: bool,
}

/// What all rows of a frame share.
struct Look<Id> {
    /// How wide the table is.
    width: usize,
    widths: Vec<usize>,
    gap: usize,
    current: Option<Id>,
    selected: Vec<Id>,
    theme: Theme,
}

/// The part of a table that a frame shows.
#[derive(Debug, Default)]
pub struct Shown {
    pub rows: Rect,
    /// Where the names of groups are, and the lines of those without entries,
    /// with the place of the group in the table.
    pub groups: Vec<(Rect, usize)>,
    /// Whether there is more before the first row and behind the last one.
    pub is_cut: (bool, bool),
}

enum Row<'a, E> {
    Blank,
    /// With how many entries the filter shows, if it hides some.
    Heading(&'a Group<E>, Option<usize>),
    Empty(&'a Group<E>),
    Entry(&'a E),
    /// What the entry of the row before has to say below it.
    Below(&'a E, &'a str),
}

impl<E: Entry> Row<'_, E> {
    /// What a click on it selects. A heading leads to its first entry.
    fn spot(&self, list: &ListState<E::Id>) -> Option<Spot> {
        match self {
            Row::Blank | Row::Empty(_) => None,
            Row::Heading(group, _) => {
                let mut entries = group.entries.iter();
                let first = entries.find(|entry| list.matches(*entry))?;
                Some(first.spot().near())
            }
            Row::Entry(entry) | Row::Below(entry, _) => Some(entry.spot()),
        }
    }

    /// The group that the row is the name of, or all of it.
    fn group(&self) -> Option<&Group<E>> {
        match self {
            Row::Heading(group, _) | Row::Empty(group) => Some(group),
            Row::Blank | Row::Entry(_) | Row::Below(..) => None,
        }
    }
}

/// The row under the cursor, with its lines and those below it.
struct Current {
    row: usize,
    /// How many rows of the table it is, with the one below it.
    rows: usize,
    lines: Vec<Line<'static>>,
}

impl Current {
    /// How many lines it takes more than other rows.
    fn extra(&self) -> usize {
        self.lines.len() - self.rows
    }
}

impl<E: Entry> Table<'_, E> {
    /// `cells` makes the cells of an entry, one per column, from clean text.
    /// Returns what is in view, unless a text stands there instead.
    pub fn draw(
        &self,
        frame: &mut Frame,
        area: Rect,
        view: &View,
        cells: impl Fn(&E) -> Vec<Span<'static>>,
    ) -> Shown {
        let theme = view.theme;
        self.list.update(self.entries());
        self.list.set_groups(self.group_starts());
        if let Some(text) = self.instead() {
            if !self.list.selected().is_empty() {
                draw_footer(frame, area, theme, self.list, false);
            }
            frame.render_widget(fit(&text, usize::from(area.width)), area);
            return Shown::default();
        }
        let mut look = self.look(area, theme, &cells);
        let rows = self.rows();
        let mut current = self.at_cursor(&rows, &look, &cells);
        if self.follow_wheel(&rows, &current, usize::from(area.height)) {
            look.current = self.list.current();
            current = self.at_cursor(&rows, &look, &cells);
        }
        let entries = rows.iter().enumerate();
        let entries = entries.filter(|(_, row)| matches!(row, Row::Entry(_)));
        self.list.set_lines(entries.map(|(line, _)| line).collect());
        let (cursor, extra) = (current.row, current.extra());
        let its_lines = cursor..cursor + current.lines.len();
        let is_cut = rows.len() + extra > usize::from(area.height);
        let area = draw_footer(frame, area, theme, self.list, is_cut);
        let first = self.first_line(&rows, its_lines.clone(), extra, usize::from(area.height));

        // Only the rows in view are worth making lines of.
        let above = rows[..cursor].iter().skip(first);
        let below = rows[cursor + current.rows..].iter();
        let one = |row: &Row<E>| {
            let spot = row.spot(self.list);
            let group = self.index_of(row);
            let lines = self.lines(row, &look, &cells).into_iter();
            lines.map(move |line| (line, spot.clone(), group))
        };
        let spot = rows[cursor].spot(self.list);
        let at_cursor = current.lines.into_iter();
        let at_cursor = at_cursor.map(|line| (line, spot.clone(), None));
        let visible = above
            .flat_map(one)
            .chain(at_cursor.skip(first.saturating_sub(cursor)))
            .chain(below.flat_map(one));
        view.hits.add(area, Target::Pane(Pane::List));
        let from = cursor.saturating_sub(first);
        let end = its_lines.end.saturating_sub(first);
        let place = area.rows().take(end).skip(from).reduce(Rect::union);
        if let Some(place) = place.filter(|_| look.current.is_some()) {
            view.hits.choose(place);
        }
        let mut groups = Vec::new();
        for ((line, spot, group), place) in visible.zip(area.rows()) {
            if let Some(spot) = spot {
                view.hits.add(place, Target::Spot(spot));
            }
            groups.extend(group.map(|group| (place, group)));
            frame.render_widget(line, place);
        }
        let end = first + usize::from(area.height);
        Shown {
            rows: area,
            groups,
            is_cut: (first > 0, end < rows.len() + extra),
        }
    }

    /// The first entry of each group that the filter lets through.
    fn group_starts(&self) -> Vec<E::Id> {
        let first = |group: &Group<E>| {
            let mut entries = group.entries.iter();
            entries
                .find(|entry| self.list.matches(*entry))
                .map(Entry::id)
        };
        self.groups.iter().filter_map(first).collect()
    }

    fn index_of(&self, row: &Row<E>) -> Option<usize> {
        let group = row.group()?;
        let mut groups = self.groups.iter();
        groups.position(|other| std::ptr::eq(other, group))
    }

    fn at_cursor(
        &self,
        rows: &[Row<E>],
        look: &Look<E::Id>,
        cells: impl Fn(&E) -> Vec<Span<'static>>,
    ) -> Current {
        let is_current = |row: &Row<E>| match row {
            Row::Entry(entry) => Some(entry.id()) == look.current,
            _ => false,
        };
        let row = rows.iter().position(is_current).unwrap_or(0);
        let below = rows.get(row + 1);
        let below = below.filter(|below| matches!(below, Row::Below(..)));
        let its_rows = [&rows[row]].into_iter().chain(below);
        let lines = its_rows.flat_map(|row| self.lines(row, look, &cells));
        Current {
            row,
            rows: 1 + usize::from(below.is_some()),
            lines: lines.collect(),
        }
    }

    /// Scrolls if the wheel was turned. `true` if the cursor had to come along.
    fn follow_wheel(&self, rows: &[Row<E>], current: &Current, height: usize) -> bool {
        let (cursor, extra) = (current.row, current.extra());
        let total = rows.len() + extra;
        // As `draw_footer` does it.
        let has_footer =
            total > height || !self.list.selected().is_empty() || !self.list.filter().is_empty();
        let height = height.saturating_sub(usize::from(has_footer));
        let Some(view) = self.list.take_wheel(total, height) else {
            return false;
        };
        let entry = |row: usize| match &rows[row] {
            Row::Entry(entry) => Some(entry.id()),
            _ => None,
        };
        let target = if cursor < view.start {
            // Its further lines go away with the cursor.
            let first = view.start.saturating_sub(extra).max(cursor + 1);
            self.list.hold(first);
            (first..rows.len()).find_map(entry)
        } else if cursor + current.lines.len() > view.end {
            (0..view.end.min(cursor)).rev().find_map(entry)
        } else {
            None
        };
        target.is_some_and(|id| self.list.go_to(&id))
    }

    fn look(
        &self,
        area: Rect,
        theme: Theme,
        cells: impl Fn(&E) -> Vec<Span<'static>>,
    ) -> Look<E::Id> {
        let gap = if area.width >= ROOMY { 4 } else { 2 };
        let room = usize::from(area.width).saturating_sub(INDENT.len());
        // All entries count, so that nothing jumps while scrolling or filtering.
        let content = self.entries().map(cells);
        Look {
            width: usize::from(area.width),
            widths: widths(self.columns, content, room, gap),
            gap,
            current: self.list.current(),
            selected: self.list.selected(),
            theme,
        }
    }

    /// One line, or several for a wrapped row under the cursor.
    fn lines(
        &self,
        row: &Row<E>,
        look: &Look<E::Id>,
        cells: impl Fn(&E) -> Vec<Span<'static>>,
    ) -> Vec<Line<'static>> {
        let entry = match row {
            Row::Blank => return vec![Line::default()],
            Row::Heading(group, shown) => return vec![heading(group, *shown, look)],
            Row::Empty(group) => {
                let text = format!("{INDENT}{}", group.empty);
                return vec![Line::styled(text, look.theme.dim())];
            }
            Row::Below(entry, text) => {
                let has_cursor = look.current == Some(entry.id());
                let style = look.theme.dim();
                let style = if has_cursor {
                    look.theme.chosen(style)
                } else {
                    style
                };
                let text = fit(text, look.width.saturating_sub(BELOW.len()));
                return vec![Line::from(vec![
                    Span::raw(BELOW),
                    Span::styled(text, style),
                ])];
            }
            Row::Entry(entry) => entry,
        };
        let id = entry.id();
        let theme = look.theme;
        let has_cursor = look.current.as_ref() == Some(&id);
        let mut cells = cells(entry);
        for (cell, column) in cells.iter_mut().zip(self.columns) {
            match column {
                Column::Sign if look.selected.contains(&id) => {
                    *cell = Span::styled(signs::SELECTED, theme.title());
                }
                Column::Sign => {}
                _ if entry.is_over() => cell.style = theme.dim(),
                Column::Name => cell.style = cell.style.patch(theme.key()),
                _ => {}
            }
            if has_cursor {
                cell.style = theme.chosen(cell.style);
            }
        }
        for ((cell, column), limit) in cells.iter_mut().zip(self.columns).zip(&look.widths) {
            if *column == Column::Title && width(&cell.content) > *limit {
                let short = entry.short_title(*limit);
                cell.content = short.map_or(cell.content.clone(), Into::into);
            }
        }
        if !has_cursor {
            return vec![self.line(Span::raw(INDENT), cells, look)];
        }
        let parts = if self.wraps {
            wrapped(cells, &look.widths)
        } else {
            vec![cells]
        };
        let cursor = Span::styled(pad(signs::CURSOR, INDENT.len()), theme.here());
        let marks = [cursor].into_iter().chain(iter::repeat(Span::raw(INDENT)));
        let lines = marks.zip(parts);
        lines
            .map(|(mark, cells)| self.line(mark, cells, look))
            .collect()
    }

    fn entries(&self) -> impl Iterator<Item = &E> {
        self.groups.iter().flat_map(|group| &group.entries)
    }

    /// The text to show instead of rows.
    fn instead(&self) -> Option<String> {
        let filter = self.list.filter();
        if filter.is_empty() {
            let empty = self.empty.filter(|_| self.entries().next().is_none());
            return empty.map(String::from);
        }
        let nothing = self.list.current().is_none();
        nothing.then(|| nothing_matches(filter))
    }

    /// With a filter, groups without a match are left out.
    fn rows(&self) -> Vec<Row<'_, E>> {
        let is_filtered = !self.list.filter().is_empty();
        let mut rows = Vec::new();
        for group in self.groups {
            let entries = group.entries.iter().filter(|e| self.list.matches(*e));
            let entries: Vec<_> = entries.collect();
            if entries.is_empty() && is_filtered {
                continue;
            }
            if !rows.is_empty() {
                rows.push(Row::Blank);
            }
            let shown = (entries.len() < group.entries.len()).then_some(entries.len());
            rows.push(Row::Heading(group, shown));
            if entries.is_empty() {
                rows.push(Row::Empty(group));
            }
            for entry in entries {
                rows.push(Row::Entry(entry));
                rows.extend(entry.below().map(|text| Row::Below(entry, text)));
            }
        }
        rows
    }

    /// The first line in view. Brings the row under the cursor into view, with
    /// what stands above it, so that the first heading can be reached, and with
    /// the end of the list. There are `extra` lines more than rows.
    fn first_line(
        &self,
        rows: &[Row<E>],
        cursor: Range<usize>,
        extra: usize,
        height: usize,
    ) -> usize {
        let is_entry = |row: &Row<E>| matches!(row, Row::Entry(_));
        let above = rows[..cursor.start].iter().rposition(is_entry);
        let start = above.map_or(0, |row| row + 1);
        let is_last = !rows.iter().skip(cursor.start + 1).any(is_entry);
        let end = if is_last {
            rows.len() + extra
        } else {
            cursor.end
        };
        let see = start..end;
        self.list.scroll(see, cursor, rows.len() + extra, height)
    }

    fn line(
        &self,
        mark: Span<'static>,
        cells: Vec<Span<'static>>,
        look: &Look<E::Id>,
    ) -> Line<'static> {
        let mut spans = vec![mark];
        let mut gap = 0;
        for ((cell, column), width) in cells.into_iter().zip(self.columns).zip(&look.widths) {
            // A column without any content needs no gap either.
            if *width == 0 {
                continue;
            }
            spans.push(Span::raw(" ".repeat(gap)));
            gap = column.gap(look.gap);
            let text = match column {
                Column::Right => pad_left(&cell.content, *width),
                _ => pad(&cell.content, *width),
            };
            spans.push(Span::styled(text, cell.style));
        }
        Line::from(spans)
    }
}

/// Uses the last row, if there is something to say: how many are selected and
/// which filter is on, and on the right the position. Returns the rest.
pub fn draw_footer<Id: Clone + PartialEq>(
    frame: &mut Frame,
    area: Rect,
    theme: Theme,
    list: &ListState<Id>,
    is_cut: bool,
) -> Rect {
    let filter = list.filter();
    let selected = list.selected().len();
    if filter.is_empty() && selected == 0 && !is_cut {
        return area;
    }
    let [rest, last] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    // A long filter may be cut, the number may not.
    let selected = (selected > 0).then(|| format!("{selected} selected"));
    let filter = (!filter.is_empty()).then(|| format!("Filter: {}", clean(filter)));
    let left: Vec<String> = selected.into_iter().chain(filter).collect();
    let position = list.position();
    let right = position.map_or(String::new(), |(at, all)| format!("{at} of {all}"));
    let room = usize::from(last.width).saturating_sub(width(&right) + 2);
    let left = fit(&left.join("   "), room);
    // The style of a whole line would also change the other text in it.
    frame.render_widget(Span::styled(left, theme.title()), last);
    let right = Line::from(Span::styled(right, theme.dim()));
    frame.render_widget(right.right_aligned(), last);
    rest
}

fn heading<E, Id>(group: &Group<E>, shown: Option<usize>, look: &Look<Id>) -> Line<'static> {
    let shown = shown.map(|shown| format!("{shown} shown"));
    let notes = [Some(group.note.clone()), shown].into_iter().flatten();
    let notes: Vec<String> = notes.filter(|note| !note.is_empty()).collect();
    let name = fit(&group.name, look.width);
    let room = look.width.saturating_sub(width(&name));
    let notes = fit(&format!("  {}", notes.join(", ")), room);
    Line::from(vec![
        Span::styled(name, look.theme.title()),
        Span::styled(notes, look.theme.dim()),
    ])
}
