//! A list of things to do, for whoever has a mouse and no key in mind.

use crossterm::event::{KeyCode, KeyEvent};
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::choices::list::List;
use super::hints::{Hint, place};
use super::shown::Shown;
use super::subject::Subject;
use crate::domain::Choice;
use crate::ui::below;
use crate::ui::hits::{Hits, Pane, Target};
use crate::ui::theme::Theme;

#[derive(Debug)]
pub(super) struct Menu {
    title: String,
    /// The ID of an entry is its number in `targets`.
    list: List,
    targets: Vec<Target>,
    /// What the entries are for.
    subject: Subject,
    shown: Shown,
}

/// What a key did to it.
pub(super) enum Picked {
    Nothing,
    Closed,
    Target(Target, Box<Subject>),
}

impl Menu {
    /// The rows for the title, one entry and the keys.
    pub const LEAST: u16 = 3;

    /// `None` without anything to do.
    pub fn new(
        title: impl Into<String>,
        entries: Vec<(String, Target)>,
        subject: Subject,
    ) -> Option<Self> {
        let (labels, targets): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        let options = labels.into_iter().enumerate().map(|(index, label)| Choice {
            via: index.to_string(),
            label,
        });
        let list = List::new(options.collect())?;
        Some(Self {
            title: title.into(),
            list,
            targets,
            subject,
            shown: Shown::default(),
        })
    }

    /// Whether it offers the report or the slides as a file or a copy, or a text for them.
    pub fn is_about_report(&self) -> bool {
        let is_it = |target: &Target| {
            matches!(
                target,
                Target::SaveReport(_)
                    | Target::SaveSlides(..)
                    | Target::CopySlides(_)
                    | Target::WriteSlides { .. }
                    | Target::OpenSlides(_)
            )
        };
        self.targets.iter().any(is_it)
    }

    /// As with every question, nothing is picked in the first moment.
    pub fn on_key(&mut self, event: KeyEvent, now: Timestamp) -> Picked {
        if event.code == KeyCode::Esc {
            return Picked::Closed;
        }
        if !self.shown.takes_answers(now) {
            return Picked::Nothing;
        }
        let picked = self.list.on_key(event);
        let index = picked.and_then(|id| id.parse::<usize>().ok());
        let target = index.and_then(|index| self.targets.get(index));
        target.map_or(Picked::Nothing, |target| {
            Picked::Target(target.clone(), Box::new(self.subject.clone()))
        })
    }

    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

    pub fn select(&mut self, id: &str) -> bool {
        self.list.select(id)
    }

    /// The rows that it needs, of `most`.
    pub fn height(&self, most: u16) -> u16 {
        below::height(self.list.len() + 2).min(most)
    }

    /// Draws it into `area`, over the whole width.
    pub fn draw(&self, frame: &mut Frame, area: Rect, theme: Theme, now: Timestamp, hits: &Hits) {
        self.shown.note(now);
        let columns = below::columns(area.width);
        // The title, and an empty row above the keys, which gives way to an entry.
        let room = usize::from(area.height).saturating_sub(2);
        let mut lines = self.list.lines(room, columns, theme);
        let entries = lines.len();
        if entries < room {
            lines.push(Line::default());
        }
        let mut hints = self.list.hints();
        hints.push(Hint::new("Esc", "Close", Target::key(KeyCode::Esc)));
        lines.push(self.list.keys(&hints, columns, theme));
        let last = lines.len() - 1;
        // It asks nothing, so it doesn't look like a question.
        let inside = below::draw_lines(frame, area, &self.title, theme.here(), lines);
        hits.add(area, Target::Pane(Pane::Dialog));
        self.list.place(hits, inside.rows().take(entries));
        if let Some(row) = inside.rows().nth(last) {
            place(hits, row, &hints);
        }
    }
}
