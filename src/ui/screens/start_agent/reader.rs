//! A long text that can only be read.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

use crossterm::event::{KeyCode, KeyEvent};

use crate::ui::screens::post::Area;

pub(super) struct Reader {
    text: String,
    is_open: bool,
    /// The first visible row.
    top: Cell<usize>,
    height: Cell<usize>,
    /// The rows in so many columns. The text can be long, so they are made only once.
    rows: RefCell<(usize, Rc<[String]>)>,
}

/// Its text can hold a secret, and must not get into a log.
impl fmt::Debug for Reader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reader")
            .field("top", &self.top)
            .finish_non_exhaustive()
    }
}

impl Reader {
    /// Folded, so it takes only one row.
    pub fn new(text: String) -> Self {
        Self {
            text,
            is_open: false,
            top: Cell::new(0),
            height: Cell::new(1),
            rows: RefCell::new((0, Rc::new([]))),
        }
    }

    /// Shows the end first, where errors usually are.
    pub fn at_end(text: String) -> Self {
        let reader = Self::new(text).open();
        reader.top.set(usize::MAX);
        reader
    }

    #[must_use]
    pub fn open(self) -> Self {
        Self {
            is_open: true,
            ..self
        }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn toggle(&mut self) {
        self.is_open = !self.is_open;
    }

    /// Whether there is nothing above to go to.
    pub fn is_at_top(&self) -> bool {
        !self.is_open || self.top.get() == 0
    }

    pub fn on_key(&mut self, event: KeyEvent) {
        let is_open = match event.code {
            KeyCode::Left => false,
            KeyCode::Right | KeyCode::Enter | KeyCode::Char(' ') => true,
            _ => self.is_open,
        };
        if !(is_open && self.is_open) {
            self.is_open = is_open;
            return;
        }
        let (top, page) = (self.top.get(), self.height.get().max(2) - 1);
        let last = self.last();
        let top = match event.code {
            KeyCode::Down | KeyCode::Enter => top + 1,
            KeyCode::Up => top.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => top + page,
            KeyCode::PageUp => top.saturating_sub(page),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => top,
        };
        self.top.set(top.min(last));
    }

    /// The last row that can be at the top.
    fn last(&self) -> usize {
        self.rows.borrow().1.len().saturating_sub(self.height.get())
    }

    /// How many rows it has.
    pub fn count(&self, columns: usize) -> usize {
        self.lay_out(columns);
        self.rows.borrow().1.len()
    }

    fn lay_out(&self, columns: usize) {
        if self.rows.borrow().0 != columns {
            let area = Area::new(self.text.clone());
            area.view(columns, 1);
            let rows = area.rows();
            let rows = rows.iter().map(|row| area.shown(row)).collect();
            self.rows.replace((columns, rows));
        }
    }

    /// The visible rows, and the numbers of the first one, of the last one and of all.
    pub fn view(&self, columns: usize, height: usize) -> (Vec<String>, [usize; 3]) {
        self.lay_out(columns);
        self.height.set(height);
        let top = self.top.get().min(self.last());
        self.top.set(top);
        let rows = Rc::clone(&self.rows.borrow().1);
        let seen: Vec<_> = rows.iter().skip(top).take(height).cloned().collect();
        let place = [top + 1, top + seen.len(), rows.len()];
        (seen, place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_log_has_the_text() {
        let reader = Reader::at_end("a secret".into());
        reader.view(80, 24);
        let text = format!("{reader:?}");
        assert!(!text.contains("secret"), "{text}");
    }
}
