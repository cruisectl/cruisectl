//! What the setup says between its questions, until the user has seen it.

use std::cell::{Cell, RefCell};

use crate::ui::text::{clean, wrap};

struct GuideSaying {
    text: String,
    /// Such as why a login failed: it helps until the user has tried again. Others go
    /// with the next answer.
    stays_until_try: bool,
    /// Nothing was answered since.
    is_new: bool,
    is_over: bool,
    was_seen: Cell<bool>,
    shown: RefCell<ShownRows>,
}

/// Which rows of a text a question had on the screen, in a window with this much room.
#[derive(Default)]
struct ShownRows {
    limit: usize,
    rows: Vec<bool>,
}

/// One row of a text.
pub(super) struct SaidRow {
    pub text: String,
    /// The text that it belongs to, and which of its rows it is.
    saying: usize,
    at: usize,
}

pub(super) struct GuideSayings {
    all: Vec<GuideSaying>,
    /// Whether something was tried since the last answer.
    has_tried: bool,
    /// The first row that is shown, if there is no room for all.
    first: Cell<usize>,
    /// Until the user scrolls, the newest text can be seen, also in another window.
    has_scrolled: Cell<bool>,
}

impl GuideSayings {
    pub fn new() -> Self {
        Self {
            all: Vec::new(),
            // What comes first helps with the first try.
            has_tried: true,
            first: Cell::new(0),
            has_scrolled: Cell::new(false),
        }
    }

    pub fn say(&mut self, text: &str) {
        self.has_scrolled.set(false);
        self.all.push(GuideSaying {
            text: text.into(),
            stays_until_try: self.has_tried,
            is_new: true,
            is_over: false,
            was_seen: Cell::new(false),
            shown: RefCell::default(),
        });
    }

    /// What to show now, in rows of up to this many columns.
    pub fn rows(&self, limit: usize) -> Vec<SaidRow> {
        let mut rows = Vec::new();
        for (saying, it) in self.all.iter().enumerate() {
            if it.is_over {
                continue;
            }
            let lines = it.text.lines().flat_map(|line| wrap(&clean(line), limit));
            let lines = lines.enumerate();
            rows.extend(lines.map(|(at, text)| SaidRow { text, saying, at }));
        }
        rows
    }

    /// The first of the rows to show, if there is room for `page` of them.
    pub fn first(&self, rows: &[SaidRow], page: usize) -> usize {
        let first = if self.has_scrolled.get() {
            self.first.get()
        } else {
            let is_new = |row: &SaidRow| self.all[row.saying].is_new;
            rows.iter().position(is_new).unwrap_or(0)
        };
        self.first.set(first.min(rows.len().saturating_sub(page)));
        self.first.get()
    }

    pub fn scroll(&self, rows: usize) {
        self.has_scrolled.set(true);
        self.first.set(self.first.get() + rows);
    }

    pub fn scroll_back(&self, rows: usize) {
        self.has_scrolled.set(true);
        self.first.set(self.first.get().saturating_sub(rows));
    }

    /// The user can read these for as long as it takes. A text was seen once each of its
    /// rows was, in one and the same width: in another one the rows are others.
    pub fn on_shown(&self, all: &[SaidRow], shown: &[SaidRow], limit: usize) {
        for row in shown {
            let saying = &self.all[row.saying];
            let mut seen = saying.shown.borrow_mut();
            if seen.limit != limit || seen.rows.is_empty() {
                let count = all.iter().filter(|it| it.saying == row.saying).count();
                *seen = ShownRows {
                    limit,
                    rows: vec![false; count],
                };
            }
            seen.rows[row.at] = true;
            if seen.rows.iter().all(|was_shown| *was_shown) {
                saying.was_seen.set(true);
            }
        }
    }

    pub fn on_answer(&mut self) {
        for saying in &mut self.all {
            saying.is_new = false;
            saying.is_over |= !saying.stays_until_try;
        }
        self.has_tried = false;
        self.has_scrolled.set(false);
    }

    pub fn on_try(&mut self) {
        for saying in &mut self.all {
            saying.is_over = true;
        }
        self.has_tried = true;
    }

    /// Everything that the user can't have read, and starts anew.
    pub fn take_unseen(&mut self) -> Vec<String> {
        let all = std::mem::replace(self, Self::new()).all;
        let unseen = all.into_iter().filter(|saying| !saying.was_seen.get());
        unseen.map(|saying| saying.text).collect()
    }
}
