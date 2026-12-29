//! A question that needs a certain word instead of a yes, such as the name of the
//! place where something will be deployed.

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;

use super::choices::page::{Asks, Entry, Page};
use super::deeds::Asked;
use super::hints::Hint;
use crate::ui::hits::{Hits, Target};
use crate::ui::theme::Theme;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Word {
    /// The question is still open.
    Open,
    /// Only the engine knows whether it is the right one.
    Typed(String),
    Cancelled,
}

#[derive(Debug)]
pub(super) struct TypedWord {
    page: Page,
    asked: Asked,
}

impl TypedWord {
    pub fn new(question: &str, asked: Asked) -> Self {
        let page = Page::whole(Asks::Way, "Please confirm", question, Entry::text());
        Self { page, asked }
    }

    pub fn asked(&self) -> &Asked {
        &self.asked
    }

    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.page.shown.takes_answers(now)
    }

    /// Nothing counts before the question was on the screen for a moment.
    pub fn on_key(&mut self, event: KeyEvent, now: Timestamp) -> Word {
        if event.code == KeyCode::Esc && self.page.shown.was_drawn() {
            return Word::Cancelled;
        }
        if !self.takes_answers(now) {
            self.page.on_early_key(event, false);
            return Word::Open;
        }
        self.page.unheard = None;
        if self.page.on_scroll_key(event) {
            return Word::Open;
        }
        self.page
            .entry
            .on_key(event)
            .map_or(Word::Open, Word::Typed)
    }

    pub fn step_back(&self) {
        self.page.shown.forget();
    }

    pub fn on_early_click(&mut self, now: Timestamp) {
        self.page.on_early_click(now);
    }

    /// It only scrolls. Nobody means the text with it.
    pub fn on_wheel(&mut self, key: KeyCode) {
        self.page.on_scroll_key(key.into());
    }

    pub fn on_paste(&mut self, text: &str) {
        self.page.on_paste(text);
    }

    pub fn point(&mut self, text: &str, limit: usize, column: usize) {
        self.page.point(text, limit, column);
    }

    pub fn height(&self, width: u16, most: u16) -> u16 {
        self.page.height(width, most)
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, theme: Theme, now: Timestamp, hits: &Hits) {
        self.page.shown.note(now);
        let mut hints = vec![
            Hint::new("Enter", "Go on", Target::key(KeyCode::Enter)),
            Hint::new("Esc", "Cancel", Target::key(KeyCode::Esc)),
        ];
        if self.page.scrolls() {
            hints.extend([
                Hint::new("Down", "Read on", Target::key(KeyCode::Down)),
                Hint::new("Up", "Back up", Target::key(KeyCode::Up)),
            ]);
        }
        let title = self.page.title;
        self.page.draw(frame, area, theme, title, &hints, hits);
    }
}
