//! Reading in what a program wrote: a cursor, a selection and a search in the
//! text of one moment.

use std::ops::RangeInclusive;

use super::addresses::addresses;
use super::cells::{cell_at, cells, find, text_between};
use super::past::{Line, Past};
use crate::protocol::HISTORY_PAGE;
use crate::terminal::{Page, Size, View};
use crate::ui::Cmd;
use crate::ui::blocks::{paragraph_end, paragraph_start};

/// A place in the text. Its order is that of the text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub line: usize,
    pub column: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Characters,
    Lines,
}

/// Where the user wants to go in lines that aren't there yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    Top,
    /// So many matches further up.
    Match {
        before: Place,
        times: usize,
    },
    /// So many starts of paragraphs further up. The first one is that of this line.
    Paragraph {
        from: usize,
        times: usize,
    },
    Climb(Climb),
}

/// The same step up again and again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Climb {
    step: Step,
    times: usize,
    /// The numbers of the first line in view and of the one with the cursor, and its
    /// column, from before the first step. Each try begins there, so it ends where it
    /// would have if all lines had been here.
    top: u64,
    line: u64,
    column: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Line,
    /// The view moves by so many lines, and the cursor only to stay in it.
    View(usize),
    /// Both move by so many lines.
    Page(usize),
}

#[derive(Debug)]
pub struct Reader {
    past: Past,
    /// The first line in view.
    top: usize,
    cursor: Place,
    /// Where the selection began.
    anchor: Option<(Place, Unit)>,
    goal: Option<Goal>,
    /// Where the cursor was before the search that is being typed.
    search_start: Option<Place>,
    /// That of the program. A pane can be smaller.
    size: Size,
}

/// What a command did.
#[derive(Debug, PartialEq, Eq)]
pub enum Did {
    Moved,
    /// To tell the user.
    Said(&'static str),
    /// The user wants to see the newest again.
    Left,
    /// It has no use here.
    Nothing,
}

/// An address isn't longer than so many lines above and below.
const MOST_WRAPS: usize = 100;
const NO_OLDER: &str = "There is no older match.";
const NO_NEWER: &str = "There is no newer match.";
const ALL_IN_VIEW: &str = "Everything is in view.";
const AT_THE_END: &str = "This is the end.";
const NOT_FURTHER: &str = "The view can't move further.";
const NO_SEARCH: &str = "No search is on.";

impl Reader {
    /// The cursor begins where the one of the program is.
    pub fn new(view: &View) -> Self {
        let past = Past::of(view);
        let last = past.lines().len().saturating_sub(1);
        let cursor = Place {
            line: usize::from(view.cursor.row).min(last),
            column: view.cursor.column,
        };
        Self {
            past,
            top: 0,
            cursor,
            anchor: None,
            goal: None,
            search_start: None,
            size: view.size,
        }
    }

    pub fn past(&mut self) -> &mut Past {
        &mut self.past
    }

    pub fn cursor(&self) -> Place {
        self.cursor
    }

    /// The column and the row of the cursor on the screen.
    pub fn cursor_in_view(&self) -> (u16, u16) {
        let row = self.cursor.line.saturating_sub(self.top);
        (self.cursor.column, u16::try_from(row).unwrap_or(u16::MAX))
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn has_selection(&self) -> bool {
        self.anchor.is_some()
    }

    /// How many lines are below the view.
    pub fn below(&self) -> usize {
        self.last_top() - self.top
    }

    /// The lines in view, each with its number.
    pub fn visible(&self) -> impl Iterator<Item = (usize, &Line)> {
        let lines = self.past.lines().iter().enumerate();
        lines.skip(self.top).take(self.size.rows.into())
    }

    pub fn line(&self, number: usize) -> Option<&Line> {
        self.past.lines().get(number)
    }

    /// The place under a point of the view.
    pub fn place_at(&self, column: u16, row: u16) -> Place {
        let line = self.top + usize::from(row);
        self.settled(Place { line, column })
    }

    /// The number of the line, as the engine counts them.
    pub fn number_of(&self, line: usize) -> u64 {
        self.past.first().saturating_add(line as u64)
    }

    /// Where the line with this number is, if it is there.
    pub fn place_of(&self, number: u64, column: u16) -> Option<Place> {
        let line = usize::try_from(number.checked_sub(self.past.first())?).ok()?;
        self.line(line).map(|_| Place { line, column })
    }

    /// The lines above are nearly in view, or something is looked for there.
    pub fn wants_more(&self) -> bool {
        self.past.has_more() && (self.goal.is_some() || self.top < HISTORY_PAGE / 4)
    }

    /// Takes older lines. Returns what to tell the user.
    pub fn take(&mut self, before: u64, page: Page, search: &str) -> Option<&'static str> {
        if let Some(new) = self.past.take(before, page) {
            self.top += new;
            self.cursor.line += new;
            if let Some((anchor, _)) = &mut self.anchor {
                anchor.line += new;
            }
            if let Some(start) = &mut self.search_start {
                start.line += new;
            }
            match &mut self.goal {
                Some(Goal::Match { before, .. }) => before.line += new,
                Some(Goal::Paragraph { from, .. }) => *from += new,
                Some(Goal::Top | Goal::Climb(_)) | None => {}
            }
        }
        self.follow_goal(search)
    }

    fn follow_goal(&mut self, search: &str) -> Option<&'static str> {
        match self.goal? {
            Goal::Top if self.past.has_more() => None,
            Goal::Top => {
                self.goal = None;
                self.go_to(Place::default());
                None
            }
            Goal::Match { before, times } => self.follow_matches(before, times, search),
            Goal::Paragraph { from, times } => {
                self.follow_paragraphs(from, times);
                None
            }
            Goal::Climb(climb) => {
                self.climb(climb);
                None
            }
        }
    }

    fn follow_matches(
        &mut self,
        mut before: Place,
        times: usize,
        search: &str,
    ) -> Option<&'static str> {
        self.goal = None;
        for done in 0..times {
            let Some(place) = self.match_before(before, search) else {
                if !self.past.has_more() {
                    return Some(NO_OLDER);
                }
                // There is none in the lines that are here.
                self.goal = Some(Goal::Match {
                    before: Place::default(),
                    times: times - done,
                });
                return None;
            };
            self.go_to(place);
            before = place;
        }
        None
    }

    fn follow_paragraphs(&mut self, mut from: usize, times: usize) {
        self.goal = None;
        for done in 0..times {
            let start = paragraph_start(|line| self.is_empty(line), from);
            if start.is_none() && self.past.has_more() {
                // All lines up to here belong to it.
                self.goal = Some(Goal::Paragraph {
                    from: 0,
                    times: times - done,
                });
                return;
            }
            from = start.unwrap_or(0);
            self.go_to(Place {
                line: from,
                column: 0,
            });
        }
    }

    /// One step more, after those that still wait for older lines.
    fn step_up(&mut self, step: Step, waiting: Option<Goal>) {
        let climb = match waiting {
            Some(Goal::Climb(climb)) if climb.step == step => Climb {
                times: climb.times + 1,
                ..climb
            },
            _ => Climb {
                step,
                times: 1,
                top: self.number_of(self.top),
                line: self.number_of(self.cursor.line),
                column: self.cursor.column,
            },
        };
        self.climb(climb);
    }

    /// Goes as far as there are lines, and on once older ones are here.
    fn climb(&mut self, climb: Climb) {
        let (Some(top), Some(start)) = (
            self.place_of(climb.top, 0),
            self.place_of(climb.line, climb.column),
        ) else {
            self.goal = None;
            return;
        };
        (self.top, self.cursor) = (top.line, start);
        let mut is_short = false;
        for _ in 0..climb.times {
            is_short |= match climb.step {
                Step::Line => self.cursor.line == 0,
                Step::View(lines) | Step::Page(lines) => self.top < lines,
            };
            self.take_step(climb.step);
        }
        let is_waiting = is_short && self.past.has_more();
        self.goal = is_waiting.then_some(Goal::Climb(climb));
    }

    fn take_step(&mut self, step: Step) {
        let Place { line, column } = self.cursor;
        let to = |lines| Place {
            line: line.saturating_sub(lines),
            column,
        };
        match step {
            Step::Line => self.go_to(to(1)),
            Step::View(lines) => self.move_view(-lines.cast_signed()),
            Step::Page(lines) => {
                self.move_view(-lines.cast_signed());
                self.go_to(to(lines));
            }
        }
    }

    fn last_top(&self) -> usize {
        let rows = usize::from(self.size.rows);
        self.past.lines().len().saturating_sub(rows)
    }

    /// The same place, or the nearest one that is there. The column can be
    /// behind the text, but not inside of a wide character.
    fn settled(&self, place: Place) -> Place {
        let line = place.line.min(self.past.lines().len().saturating_sub(1));
        let column = place.column.min(self.size.columns.saturating_sub(1));
        let row = self.line(line).map(|line| &line.row);
        let cell = row.and_then(|row| cell_at(row, column));
        Place {
            line,
            column: cell.map_or(column, |cell| cell.column),
        }
    }

    /// Puts the cursor there and brings it into view.
    pub fn go_to(&mut self, place: Place) {
        self.cursor = self.settled(place);
        let rows = usize::from(self.size.rows).max(1);
        let first = (self.cursor.line + 1).saturating_sub(rows);
        self.top = self.top.clamp(first, self.cursor.line);
    }

    /// Gives up what waits for older lines.
    pub fn stay(&mut self) {
        self.goal = None;
    }

    /// Scrolls down, or up if negative. The cursor stays in view.
    pub fn scroll(&mut self, lines: isize) {
        let waiting = self.goal.take();
        if lines < 0 {
            self.step_up(Step::View(lines.unsigned_abs()), waiting);
        } else {
            self.move_view(lines);
        }
    }

    fn move_view(&mut self, lines: isize) {
        self.top = self.top.saturating_add_signed(lines).min(self.last_top());
        let last = self.top + usize::from(self.size.rows).saturating_sub(1);
        self.cursor.line = self.cursor.line.clamp(self.top, last);
        self.cursor = self.settled(self.cursor);
    }

    pub fn on_cmd(&mut self, cmd: Cmd, search: &str) -> Did {
        let waiting = self.goal.take();
        let Place { line, column } = self.cursor;
        let to = |line, column| Place { line, column };
        let half = usize::from(self.size.rows / 2).max(1);
        // Two lines stay in view, as in Vim.
        let page = usize::from(self.size.rows.saturating_sub(2)).max(1);
        match cmd {
            Cmd::MoveDown => self.go_to(to(line + 1, column)),
            Cmd::MoveUp => self.step_up(Step::Line, waiting),
            Cmd::MoveLeft => self.go_to(to(line, column.saturating_sub(1))),
            Cmd::MoveRight => self.go_to(to(line, self.after(self.cursor))),
            Cmd::HalfDown | Cmd::PageDown => {
                let lines = if cmd == Cmd::HalfDown { half } else { page };
                self.move_view(lines.cast_signed());
                self.go_to(to(line + lines, column));
            }
            Cmd::HalfUp => self.step_up(Step::Page(half), waiting),
            Cmd::PageUp => self.step_up(Step::Page(page), waiting),
            Cmd::ScrollDown | Cmd::ScrollUp | Cmd::Center
                if self.last_top() == 0 && !self.past.has_more() =>
            {
                return Did::Said(ALL_IN_VIEW);
            }
            Cmd::ScrollDown if self.top == self.last_top() => return Did::Said(AT_THE_END),
            Cmd::ScrollUp if self.top == 0 && !self.past.has_more() => {
                return Did::Said(NOT_FURTHER);
            }
            Cmd::ScrollDown => self.move_view(1),
            Cmd::ScrollUp => self.step_up(Step::View(1), waiting),
            Cmd::Center => {
                let above = usize::from(self.size.rows / 2);
                let top = line.saturating_sub(above).min(self.last_top());
                if top == self.top {
                    return Did::Said(NOT_FURTHER);
                }
                self.top = top;
            }
            Cmd::NextBlock => {
                let last = self.past.lines().len().saturating_sub(1);
                let end = paragraph_end(|line| self.is_empty(line), line, last);
                // Without an empty line behind it, the paragraph has all of its last line.
                let column = if self.is_empty(end) { 0 } else { u16::MAX };
                self.go_to(to(end, column));
            }
            Cmd::PreviousBlock => {
                let (from, times) = match waiting {
                    Some(Goal::Paragraph { from, times }) => (from, times + 1),
                    _ => (line, 1),
                };
                self.follow_paragraphs(from, times);
            }
            Cmd::Top => {
                self.goal = Some(Goal::Top);
                self.follow_goal(search);
            }
            Cmd::Bottom => return Did::Left,
            Cmd::Select => self.toggle(Unit::Characters),
            Cmd::SelectLines => self.toggle(Unit::Lines),
            Cmd::NextMatch | Cmd::PreviousMatch if search.is_empty() => {
                return Did::Said(NO_SEARCH);
            }
            Cmd::NextMatch => return self.go_to_newer(search),
            Cmd::PreviousMatch => return self.go_to_older(waiting, search),
            _ => return Did::Nothing,
        }
        Did::Moved
    }

    fn is_empty(&self, number: usize) -> bool {
        let line = self.line(number);
        line.is_none_or(|line| line.row.text().trim().is_empty())
    }

    /// The column behind the character at the place.
    fn after(&self, place: Place) -> u16 {
        let row = self.line(place.line).map(|line| &line.row);
        let cell = row.and_then(|row| cell_at(row, place.column));
        cell.map_or(place.column + 1, |cell| cell.column + cell.width)
    }

    fn go_to_newer(&mut self, search: &str) -> Did {
        match self.match_after(self.cursor, search) {
            Some(place) => {
                self.go_to(place);
                Did::Moved
            }
            None => Did::Said(NO_NEWER),
        }
    }

    fn go_to_older(&mut self, waiting: Option<Goal>, search: &str) -> Did {
        let (before, times) = match waiting {
            Some(Goal::Match { before, times }) => (before, times + 1),
            _ => (self.cursor, 1),
        };
        let told = self.follow_matches(before, times, search);
        told.map_or(Did::Moved, Did::Said)
    }

    /// While the user types a search: the newest match up to where it began, or
    /// else the next one below, or else one in the lines that aren't here yet.
    pub fn look_for(&mut self, search: &str) {
        self.goal = None;
        let start = *self.search_start.get_or_insert(self.cursor);
        let behind = Place {
            column: u16::MAX,
            ..start
        };
        let found = self.match_before(behind, search);
        let found = found.or_else(|| self.match_after(start, search));
        match found {
            Some(place) => self.go_to(place),
            None if !search.is_empty() && self.past.has_more() => {
                self.goal = Some(Goal::Match {
                    before: Place::default(),
                    times: 1,
                });
            }
            None => self.go_to(start),
        }
    }

    /// The next search begins at the cursor.
    pub fn keep_search(&mut self) {
        self.search_start = None;
    }

    fn matches(&self, line: usize, search: &str) -> impl DoubleEndedIterator<Item = Place> + use<> {
        let found = self.line(line).map(|line| find(&line.row, search));
        let places = found.unwrap_or_default().into_iter();
        places.map(move |(column, _)| Place { line, column })
    }

    fn match_before(&self, place: Place, search: &str) -> Option<Place> {
        let lines = (0..=place.line).rev();
        let mut found = lines.flat_map(|line| self.matches(line, search).rev());
        found.find(|found| *found < place)
    }

    fn match_after(&self, place: Place, search: &str) -> Option<Place> {
        let lines = place.line..self.past.lines().len();
        let mut found = lines.flat_map(|line| self.matches(line, search));
        found.find(|found| *found > place)
    }

    fn toggle(&mut self, unit: Unit) {
        self.anchor = match self.anchor {
            Some((_, before)) if before == unit => None,
            Some((place, _)) => Some((place, unit)),
            None => Some((self.cursor, unit)),
        };
    }

    /// Selects from one place to another, as the mouse does.
    pub fn select(&mut self, from: Place, to: Place) {
        self.stay();
        self.anchor = Some((from, Unit::Characters));
        self.go_to(to);
    }

    pub fn clear_selection(&mut self) {
        self.stay();
        self.anchor = None;
    }

    /// The first and the last selected column of a line.
    pub fn selected_in(&self, line: usize) -> Option<(u16, u16)> {
        let (anchor, unit) = self.anchor?;
        let first = anchor.min(self.cursor);
        let last = anchor.max(self.cursor);
        if !(first.line..=last.line).contains(&line) {
            return None;
        }
        if unit == Unit::Lines {
            return Some((0, u16::MAX));
        }
        let start = if line == first.line { first.column } else { 0 };
        let end = if line == last.line {
            self.after(last).saturating_sub(1)
        } else {
            u16::MAX
        };
        Some((start, end))
    }

    /// The selected text, or else the line of the cursor. A line that only
    /// continues because the window is narrow stays one line.
    pub fn copied(&self) -> String {
        let lines = match self.anchor {
            Some((anchor, _)) => {
                anchor.line.min(self.cursor.line)..=anchor.line.max(self.cursor.line)
            }
            None => self.cursor.line..=self.cursor.line,
        };
        let last = *lines.end();
        let mut text = String::new();
        for number in lines {
            let Some(line) = self.line(number) else {
                continue;
            };
            let (start, end) = self.selected_in(number).unwrap_or((0, u16::MAX));
            let part = text_between(&line.row, start, end);
            let goes_on = line.row.wraps && number < last;
            text.push_str(if goes_on { &part } else { part.trim_end() });
            if goes_on && end >= line.row.width() {
                text.push_str(&" ".repeat(self.spaces_before_wrap(number)));
            }
            if !goes_on && number < last {
                text.push('\n');
            }
        }
        text
    }

    /// A row comes without the spaces at its end. If the text goes on below, they
    /// belong to it, but not the one column where a wide character had no room.
    fn spaces_before_wrap(&self, number: usize) -> usize {
        let lines = self.line(number).zip(self.line(number + 1));
        let Some((line, next)) = lines else {
            return 0;
        };
        let missing = self.size.columns.saturating_sub(line.row.width());
        let is_wide = cell_at(&next.row, 0).is_some_and(|cell| cell.width == 2);
        if missing == 1 && is_wide {
            return 0;
        }
        missing.into()
    }

    /// The address at a place: behind a link, or in the text itself.
    pub fn link_at(&self, place: Place) -> Option<String> {
        let line = self.line(place.line)?;
        let link = cell_at(&line.row, place.column).and_then(|cell| cell.link);
        if let Some(address) = link.and_then(|link| line.address(link)) {
            return Some(address.into());
        }
        let mut written = self.addresses_in(place.line).into_iter();
        let here = written.find(|(places, _)| places.contains(&place));
        here.map(|(_, address)| address)
    }

    /// The first one of the line, for a cursor beside it.
    pub fn link_in(&self, number: usize) -> Option<String> {
        let line = self.line(number)?;
        let link = cells(&line.row).find_map(|cell| Some((cell.column, line.address(cell.link?)?)));
        let written = self.addresses_in(number).into_iter();
        let mut written = written.filter(|(places, _)| places.end().line >= number);
        match (link, written.next()) {
            (Some((column, _)), Some((places, address)))
                if *places.start()
                    < (Place {
                        line: number,
                        column,
                    }) =>
            {
                Some(address)
            }
            (Some((_, address)), _) => Some(address.into()),
            (None, written) => written.map(|(_, address)| address),
        }
    }

    /// The addresses in the text of this line and of those that it was wrapped into.
    fn addresses_in(&self, number: usize) -> Vec<(RangeInclusive<Place>, String)> {
        let goes_on = |number: &usize| self.line(*number).is_some_and(|line| line.row.wraps);
        let above = (0..number).rev().take_while(goes_on).take(MOST_WRAPS);
        let below = (number..).take_while(goes_on).take(MOST_WRAPS);
        let (first, last) = (number - above.count(), number + below.count());
        let mut text = String::new();
        // For each byte of the text, the place of its character.
        let mut places = Vec::new();
        for number in first..=last {
            let Some(line) = self.line(number) else {
                break;
            };
            for cell in cells(&line.row) {
                text.push_str(cell.text);
                let place = Place {
                    line: number,
                    column: cell.column,
                };
                places.resize(text.len(), place);
            }
            if number < last {
                text.push_str(&" ".repeat(self.spaces_before_wrap(number)));
                let place = Place {
                    line: number,
                    column: line.row.width(),
                };
                places.resize(text.len(), place);
            }
        }
        let found = addresses(&text).into_iter();
        let with_places = found.map(|(range, address)| {
            let last = places[range.end - 1];
            (places[range.start]..=last, address)
        });
        with_places.collect()
    }
}

#[cfg(test)]
mod tests;
