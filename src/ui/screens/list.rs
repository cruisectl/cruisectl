//! The cursor, the filter and the selection of a list.

use std::cell::{Cell, RefCell};
use std::ops::Range;

use super::words::{CLEAR_FILTER, CLEAR_SELECTION, not_connected};
use crate::domain::Snapshot;
use crate::ui::Cmd;
use crate::ui::blocks::{next_start, previous_start};
use crate::ui::hits::Spot;
use crate::ui::text::clean;

/// Something that a list shows in a row of its own.
pub trait Entry {
    type Id: Clone + PartialEq;

    fn id(&self) -> Self::Id;

    /// What a click on its row selects.
    fn spot(&self) -> Spot;

    /// What the filter looks through.
    fn texts(&self) -> Vec<&str>;

    /// Whether the filter finds it. `wanted` is in lowercase and not empty.
    fn matches(&self, wanted: &str) -> bool {
        let mut texts = self.texts().into_iter();
        texts.any(|text| clean(text).to_lowercase().contains(wanted))
    }

    /// Whether nothing is left to do about it, so that its row is pale. Not if it failed.
    /// Only for lists that tell under a heading what is over.
    fn is_over(&self) -> bool {
        false
    }

    /// The title in at most `columns`, if it is not simply cut at its end.
    fn short_title(&self, _columns: usize) -> Option<String> {
        None
    }
}

/// Where the user is in a list. It holds IDs, not positions, so the cursor
/// stays on its item when others come and go.
///
/// Call [`update`](Self::update) with the newest entries before anything else.
pub struct ListState<Id> {
    filter: String,
    /// Whether a cursor on the first row stays there when others come first.
    follows_first: bool,
    place: RefCell<Place<Id>>,
    /// The first visible row, and how many fit.
    offset: Cell<usize>,
    height: Cell<usize>,
    /// How many lines of an item too tall for the screen are scrolled away, and
    /// how many can be.
    inside: Cell<usize>,
    most_inside: Cell<usize>,
    /// Whether the view stays where it is as long as the cursor is in it. The
    /// keys end that.
    is_held: Cell<bool>,
    /// Lines that the wheel wants to scroll with the next frame.
    wheel: Cell<isize>,
    /// Whether the last frame had room for all rows.
    fits: Cell<bool>,
    /// Whether the next frame puts the row under the cursor in the middle.
    centers: Cell<bool>,
    /// The first shown item of each group, from the last frame.
    groups: RefCell<Vec<Id>>,
    drawn: RefCell<Drawn>,
    /// The line that the next frame has at its end, counted as in [`Drawn`].
    ends_at: Cell<Option<usize>>,
}

/// Where the rows were in the last frame. All lines are counted as if the row under the
/// cursor had only one, because its further lines go away with the cursor.
#[derive(Default)]
struct Drawn {
    /// The line of each shown item.
    items: Vec<usize>,
    /// With headings and empty lines.
    total: usize,
    cursor: usize,
    /// The further lines of the row under the cursor.
    extra: usize,
}

impl Drawn {
    /// The line at this place of the frame, if that began at the first one.
    fn line_at(&self, place: usize) -> usize {
        let is_below = place > self.cursor;
        let above = if is_below { self.extra } else { 0 };
        place.saturating_sub(above).max(self.cursor.min(place))
    }
}

struct Place<Id> {
    cursor: Option<Id>,
    is_first: bool,
    /// Every item, and those that the filter lets through.
    all: Vec<Id>,
    shown: Vec<Id>,
    selected: Vec<Id>,
}

impl<Id: Clone + PartialEq> ListState<Id> {
    pub fn new() -> Self {
        let place = Place {
            cursor: None,
            is_first: true,
            all: Vec::new(),
            shown: Vec::new(),
            selected: Vec::new(),
        };
        Self {
            filter: String::new(),
            follows_first: false,
            place: RefCell::new(place),
            offset: Cell::new(0),
            height: Cell::new(0),
            inside: Cell::new(0),
            most_inside: Cell::new(0),
            is_held: Cell::new(false),
            wheel: Cell::new(0),
            fits: Cell::new(false),
            centers: Cell::new(false),
            groups: RefCell::new(Vec::new()),
            drawn: RefCell::default(),
            ends_at: Cell::new(None),
        }
    }

    /// For lists that grow at the top: until the cursor leaves the first row, it
    /// stays on the newest entry.
    pub fn following_first() -> Self {
        Self {
            follows_first: true,
            ..Self::new()
        }
    }

    /// Takes over the newest entries, in the order of the list. A cursor whose
    /// item is gone or hidden goes to the nearest one.
    pub fn update<'a, E>(&self, entries: impl IntoIterator<Item = &'a E>)
    where
        E: Entry<Id = Id> + 'a,
    {
        let entries = entries.into_iter().map(|e| (e.id(), self.matches(e)));
        let (all, matching): (Vec<Id>, Vec<bool>) = entries.unzip();
        let pairs = all.iter().zip(matching);
        let shown = pairs.filter(|(_, matches)| *matches);
        let shown: Vec<Id> = shown.map(|(id, _)| id.clone()).collect();
        let mut place = self.place.borrow_mut();
        let selected = all.iter().filter(|id| place.selected.contains(id));
        place.selected = selected.cloned().collect();
        // An item that is gone still has its place in the old order.
        if place.cursor.as_ref().is_none_or(|id| all.contains(id)) {
            place.all = all;
        }
        let target = if self.follows_first && place.is_first {
            shown.first().cloned()
        } else {
            nearest(place.cursor.as_ref(), &place.all, &shown)
        };
        if target.is_some() {
            if place.cursor != target {
                self.inside.set(0);
            }
            place.cursor = target;
        }
        place.shown = shown;
    }

    /// Whether the filter lets the entry through.
    pub fn matches(&self, entry: &impl Entry<Id = Id>) -> bool {
        let wanted = self.filter.trim().to_lowercase();
        wanted.is_empty() || entry.matches(&wanted)
    }

    /// The item under the cursor, unless the filter hides everything.
    pub fn current(&self) -> Option<Id> {
        let place = self.place.borrow();
        let cursor = place.cursor.clone();
        cursor.filter(|id| place.shown.contains(id))
    }

    /// The number of the row under the cursor, from 1, and of all shown rows.
    pub fn position(&self) -> Option<(usize, usize)> {
        let place = self.place.borrow();
        let index = place.index()?;
        Some((index + 1, place.shown.len()))
    }

    /// Goes down, or up if `steps` is negative, and stops at the ends.
    pub fn move_by(&mut self, steps: isize) {
        self.is_held.set(false);
        self.ends_at.set(None);
        let place = self.place.get_mut();
        let last = place.shown.len().saturating_sub(1);
        if let Some(index) = place.index() {
            let target = index.saturating_add_signed(steps).min(last);
            if target != index {
                self.inside.set(0);
            }
            place.cursor = place.shown.get(target).cloned();
            place.is_first = target == 0;
        }
    }

    /// Puts the cursor on an item without moving the view. `false` if the item
    /// is not shown.
    pub fn go_to(&self, id: &Id) -> bool {
        let mut place = self.place.borrow_mut();
        let Some(index) = place.shown.iter().position(|shown| shown == id) else {
            return false;
        };
        if place.cursor.as_ref() != Some(id) {
            self.inside.set(0);
        }
        place.cursor = Some(id.clone());
        place.is_first = index == 0;
        self.is_held.set(true);
        self.ends_at.set(None);
        true
    }

    /// Scrolls with the next frame, which knows how many lines there are. An
    /// item too tall for the screen is scrolled to its end first.
    pub fn turn_wheel(&mut self, lines: isize) {
        let inside = self.inside.get().saturating_add_signed(lines);
        let inside = inside.min(self.most_inside.get());
        if inside == self.inside.get() {
            self.wheel.set(self.wheel.get() + lines);
        }
        self.inside.set(inside);
    }

    /// The lines in view after the wheel, if it was used. From then on the view
    /// is held.
    pub fn take_wheel(&self, total: usize, height: usize) -> Option<Range<usize>> {
        let lines = self.wheel.take();
        if lines == 0 {
            return None;
        }
        let last = total.saturating_sub(height);
        let first = self.offset.get().saturating_add_signed(lines).min(last);
        self.hold(first);
        Some(first..first + height)
    }

    /// Keeps the view at this line as long as the cursor is in it.
    pub fn hold(&self, first: usize) {
        self.offset.set(first);
        self.is_held.set(true);
    }

    pub fn top(&mut self) {
        self.inside.set(0);
        self.move_by(isize::MIN);
    }

    pub fn bottom(&mut self) {
        self.move_by(isize::MAX);
    }

    /// Goes half a page down, or up if `direction` is -1.
    pub fn half_page(&mut self, direction: isize) {
        let steps = direction * isize::try_from(self.height.get() / 2).unwrap_or(1).max(1);
        if !self.goes_inside(steps) {
            self.move_by(steps);
        }
    }

    /// Turns the page. Two lines stay in view, and the cursor goes to the first or last row
    /// of the new page, as in Vim. At the ends it goes to the very first or last row.
    fn page(&mut self, is_down: bool) {
        let height = self.height.get();
        let step = height.saturating_sub(2).max(1).cast_signed();
        let direction = if is_down { 1 } else { -1 };
        if self.goes_inside(direction * step) {
            return;
        }
        let drawn = self.drawn.get_mut();
        let first = self.offset.get();
        let end = first + height;
        let is_at_end = if is_down {
            end >= drawn.total + drawn.extra
        } else {
            first == 0
        };
        if is_at_end {
            return self.move_by(if is_down { isize::MAX } else { isize::MIN });
        }
        // Small windows still go on by a line.
        let (line, row) = if is_down {
            let line = drawn.line_at(end.saturating_sub(2));
            let line = line.max(drawn.line_at(first) + 1);
            self.offset.set(line);
            (line, drawn.items.partition_point(|item| *item < line))
        } else {
            let last = drawn.line_at(end.saturating_sub(1));
            let line = drawn.line_at(first + 1).min(last.saturating_sub(1));
            self.offset.set((line + 1).saturating_sub(height));
            let rows = drawn.items.partition_point(|item| *item <= line);
            (line, rows.saturating_sub(1))
        };
        let row = row.min(drawn.items.len().saturating_sub(1));
        // For the next page, if that is turned before anything is drawn.
        drawn.cursor = drawn.items.get(row).copied().unwrap_or(0);
        drawn.extra = 0;
        let item = self.place.get_mut().shown.get(row).cloned();
        if item.is_some_and(|item| self.go_to(&item)) && !is_down {
            self.ends_at.set(Some(line));
        }
    }

    /// Scrolls through an item too tall for the screen. `false` if there is nothing more of
    /// it in this direction.
    fn goes_inside(&mut self, lines: isize) -> bool {
        self.is_held.set(false);
        let inside = self.inside.get();
        let target = inside.saturating_add_signed(lines);
        let target = target.min(self.most_inside.get());
        if target == inside {
            return false;
        }
        self.inside.set(target);
        // Who reads on in the newest item does not want to lose it to a newer one.
        let place = self.place.get_mut();
        place.is_first = target == 0 && place.index() == Some(0);
        true
    }

    /// Tells where the groups begin, in the order of the list.
    pub fn set_groups(&self, starts: Vec<Id>) {
        self.groups.replace(starts);
    }

    /// Tells in which line each shown item is, if each has only one.
    pub fn set_lines(&self, items: Vec<usize>) {
        self.drawn.borrow_mut().items = items;
    }

    /// Goes to the first item of the next group, or of this one or the one before.
    fn go_to_group(&mut self, is_next: bool) {
        let place = self.place.borrow();
        let Some(index) = place.index() else {
            return;
        };
        let groups = self.groups.borrow();
        let starts = groups.iter();
        let starts = starts.filter_map(|id| place.shown.iter().position(|shown| shown == id));
        let starts: Vec<usize> = starts.collect();
        let target = if is_next {
            next_start(&starts, index, place.shown.len() - 1)
        } else {
            previous_start(&starts, index)
        };
        drop((place, groups));
        self.move_by(target.cast_signed() - index.cast_signed());
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn is_filtered(&self) -> bool {
        !self.filter.is_empty()
    }

    /// Whether a filter is on and leaves something.
    pub fn has_match(&self) -> bool {
        self.is_filtered() && self.current().is_some()
    }

    /// Whether the empty list says that this service is not set up, for a screen that shows
    /// [`not_connected`] there.
    pub fn says_not_connected(&self, s: &Snapshot, service: &'static str) -> bool {
        let is_empty = !self.is_filtered() && self.current().is_none();
        is_empty && not_connected(s, service).is_some()
    }

    /// Spaces alone filter nothing.
    pub fn set_filter(&mut self, text: &str) {
        let is_blank = text.trim().is_empty();
        self.filter = if is_blank { "" } else { text }.to_string();
        if is_blank {
            // What the filter has found keeps the cursor.
            let place = self.place.get_mut();
            place.is_first = place.cursor.is_none() || place.cursor.as_ref() == place.all.first();
        }
    }

    /// The commands for the hints that every list has.
    pub fn hints(&self) -> Vec<Cmd> {
        let can_clear = !self.filter.is_empty() || !self.selected().is_empty();
        let back = can_clear.then_some(Cmd::Back);
        back.into_iter().chain([Cmd::Filter]).collect()
    }

    /// What `Back` clears, in the order of [`Self::on_cmd`].
    pub fn name_of_back(&self) -> Option<&'static str> {
        if !self.selected().is_empty() {
            return Some(CLEAR_SELECTION);
        }
        (!self.filter.is_empty()).then_some(CLEAR_FILTER)
    }

    /// Selects the item under the cursor, or takes it out of the selection.
    pub fn toggle_select(&mut self) {
        let Some(id) = self.current() else {
            return;
        };
        let selected = &mut self.place.get_mut().selected;
        match selected.iter().position(|other| *other == id) {
            Some(index) => {
                selected.remove(index);
            }
            None => selected.push(id),
        }
    }

    /// The selected items in the order of the list, hidden ones included.
    pub fn selected(&self) -> Vec<Id> {
        self.place.borrow().selected.clone()
    }

    pub fn clear_selection(&mut self) {
        self.place.get_mut().selected.clear();
    }

    /// Takes these items out of the selection.
    pub fn deselect(&self, ids: &[Id]) {
        let mut place = self.place.borrow_mut();
        place.selected.retain(|id| !ids.contains(id));
    }

    /// Runs the commands that every list has. `false` means that this was not
    /// one of them, that there was nothing for `Back` to clear, no match, or nothing
    /// to scroll.
    pub fn on_cmd(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::MoveDown => self.move_by(1),
            Cmd::MoveUp => self.move_by(-1),
            // The filter hides everything else, so the next row is a match.
            Cmd::NextMatch if self.has_match() => self.move_by(1),
            Cmd::PreviousMatch if self.has_match() => self.move_by(-1),
            Cmd::Top => self.top(),
            Cmd::Bottom => self.bottom(),
            Cmd::HalfDown => self.half_page(1),
            Cmd::HalfUp => self.half_page(-1),
            Cmd::PageDown => self.page(true),
            Cmd::PageUp => self.page(false),
            // Without any row, there is nothing to say about the view.
            Cmd::ScrollDown | Cmd::ScrollUp | Cmd::Center if self.current().is_none() => {}
            Cmd::ScrollDown | Cmd::ScrollUp | Cmd::Center if self.fits.get() => return false,
            Cmd::ScrollDown => self.turn_wheel(1),
            Cmd::ScrollUp => self.turn_wheel(-1),
            Cmd::NextBlock => self.go_to_group(true),
            Cmd::PreviousBlock => self.go_to_group(false),
            Cmd::Center => self.centers.set(true),
            Cmd::Back if !self.selected().is_empty() => self.clear_selection(),
            Cmd::Back if !self.filter.is_empty() => self.set_filter(""),
            _ => return false,
        }
        true
    }

    /// The first row to draw when `height` of `total` rows fit. As little as
    /// possible moves. `see` are the rows to bring into view, such as the one
    /// under the cursor and its heading; if they do not fit, the rows of the
    /// `cursor` win. If even those do not fit, [`half_page`](Self::half_page)
    /// goes through them.
    pub fn scroll(
        &self,
        see: Range<usize>,
        cursor: Range<usize>,
        total: usize,
        height: usize,
    ) -> usize {
        let last = total.saturating_sub(height);
        self.fits.set(last == 0);
        if self.centers.take() {
            let above = height.saturating_sub(cursor.len()) / 2;
            self.hold(cursor.start.saturating_sub(above));
        }
        let extra = cursor.len().saturating_sub(1);
        if let Some(line) = self.ends_at.take() {
            let below = if line < cursor.start { 0 } else { extra };
            self.hold((line + below + 1).saturating_sub(height));
        }
        let mut drawn = self.drawn.borrow_mut();
        (drawn.cursor, drawn.extra) = (cursor.start, extra);
        drawn.total = total.saturating_sub(extra);
        let held = self.offset.get().min(last);
        if self.is_held.get() && held <= cursor.start && cursor.end <= held + height {
            self.inside.set(0);
            self.most_inside.set(0);
            self.offset.set(held);
            self.height.set(height);
            return held;
        }
        let sees_cursor = see.start + height > cursor.start;
        let start = if sees_cursor { see.start } else { cursor.start };
        let most_inside = cursor.end.saturating_sub(start + height);
        let inside = self.inside.get().min(most_inside);
        let offset = if most_inside > 0 {
            start + inside
        } else {
            self.offset
                .get()
                .max(see.end.saturating_sub(height))
                .min(see.start)
                .max(cursor.end.saturating_sub(height))
                .min(last)
        };
        self.inside.set(inside);
        self.most_inside.set(most_inside);
        self.offset.set(offset);
        self.height.set(height);
        offset
    }
}

impl<Id: PartialEq> Place<Id> {
    /// Where the cursor is among the shown items.
    fn index(&self) -> Option<usize> {
        let cursor = self.cursor.as_ref()?;
        self.shown.iter().position(|id| id == cursor)
    }
}

/// The shown item at the cursor or else the next one, the one before, or the
/// first. `order` holds the cursor and its neighbors.
fn nearest<Id: Clone + PartialEq>(cursor: Option<&Id>, order: &[Id], shown: &[Id]) -> Option<Id> {
    let start = order.iter().position(|id| Some(id) == cursor).unwrap_or(0);
    let (before, after) = order.split_at(start);
    let mut candidates = after.iter().chain(before.iter().rev());
    let found = candidates.find(|id| shown.contains(id));
    found.or(shown.first()).cloned()
}

#[cfg(test)]
mod tests;
