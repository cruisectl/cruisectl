//! A text that has to be read to its end before the user can say yes to it.

use std::cell::Cell;

use crossterm::event::KeyCode;
use ratatui::layout::Rect;

use super::settle::words::Text;
use super::start::page::hint;
use crate::ui::app::hints::Hint;

#[derive(Debug)]
pub struct Reader {
    /// The first visible row, and the last one that can be the first.
    top: Cell<usize>,
    last_top: Cell<usize>,
    /// How many rows are visible.
    room: Cell<usize>,
    /// Whether the end was on the screen.
    is_read: Cell<bool>,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            top: Cell::default(),
            last_top: Cell::default(),
            room: Cell::new(1),
            is_read: Cell::default(),
        }
    }
}

impl Reader {
    /// There is something else to read.
    pub fn start_anew(&mut self) {
        self.top.set(0);
        self.is_read.set(false);
    }

    pub fn is_read(&self) -> bool {
        self.is_read.get()
    }

    /// The rows of the texts that fit there.
    pub fn visible(&self, texts: &[Text], area: Rect) -> Vec<String> {
        let columns = usize::from(area.width);
        let rows: Vec<String> = texts.iter().flat_map(|text| text.rows(columns)).collect();
        let room = usize::from(area.height);
        self.room.set(room.max(1));
        self.last_top.set(rows.len().saturating_sub(room.max(1)));
        self.top.set(self.top.get().min(self.last_top.get()));
        if self.top.get() == self.last_top.get() {
            self.is_read.set(true);
        }
        rows.into_iter().skip(self.top.get()).take(room).collect()
    }

    pub fn scroll(&self, code: KeyCode) {
        // A row stays, so that nobody loses the place.
        let page = self.room.get().saturating_sub(1).max(1);
        let top = self.top.get();
        let top = match code {
            KeyCode::PageDown => top + page,
            KeyCode::PageUp => top.saturating_sub(page),
            KeyCode::Down | KeyCode::Char('j') => top + 1,
            KeyCode::Up | KeyCode::Char('k') => top.saturating_sub(1),
            _ => top,
        };
        self.top.set(top.min(self.last_top.get()));
    }

    /// The keys that show more of it, as far as there is more.
    pub fn hints(&self) -> [Option<Hint>; 2] {
        let top = self.top.get();
        let below = (top < self.last_top.get()).then(|| hint("PgDn", "Read on", KeyCode::PageDown));
        let above = (top > 0).then(|| hint("PgUp", "Up", KeyCode::PageUp));
        [below, above]
    }
}
