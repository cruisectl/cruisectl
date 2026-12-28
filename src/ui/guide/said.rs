//! What the setup says between its questions, until the user has seen it.

use std::cell::Cell;

struct Saying {
    text: String,
    /// Such as why a login failed: it helps until the user has tried again. Others go
    /// with the next answer.
    stays_until_try: bool,
    was_seen: bool,
    is_over: bool,
}

pub(super) struct Said {
    all: Vec<Saying>,
    /// Whether something was tried since the last answer.
    has_tried: bool,
    /// The first row that is shown, if there is no room for all.
    pub first: Cell<usize>,
    /// Whether the end was on the screen with a question. The rows go by without a gap,
    /// so all the others were too.
    pub has_shown_end: Cell<bool>,
}

impl Said {
    pub fn new() -> Self {
        Self {
            all: Vec::new(),
            // What comes first helps with the first try.
            has_tried: true,
            first: Cell::new(0),
            has_shown_end: Cell::new(false),
        }
    }

    pub fn say(&mut self, text: &str) {
        self.has_shown_end.set(false);
        self.all.push(Saying {
            text: text.into(),
            stays_until_try: self.has_tried,
            was_seen: false,
            is_over: false,
        });
    }

    /// What to show now.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        let shown = self.all.iter().filter(|saying| !saying.is_over);
        shown.map(|saying| saying.text.as_str())
    }

    pub fn on_answer(&mut self) {
        let has_seen = self.has_shown_end.get();
        for saying in self.all.iter_mut().filter(|saying| !saying.is_over) {
            saying.was_seen |= has_seen;
            saying.is_over = !saying.stays_until_try;
        }
        self.has_tried = false;
        self.first.set(0);
    }

    pub fn on_try(&mut self) {
        for saying in &mut self.all {
            saying.is_over = true;
        }
        self.has_tried = true;
        self.first.set(0);
    }

    /// Everything that the user can't have read, and starts anew.
    pub fn take_unseen(&mut self) -> Vec<String> {
        let all = std::mem::replace(self, Self::new()).all;
        let unseen = all.into_iter().filter(|saying| !saying.was_seen);
        unseen.map(|saying| saying.text).collect()
    }
}
