//! An address for the user to copy, where no browser can be started, and the same for a picture.

use crossterm::event::KeyCode;
use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;

use super::hints::{Hint, place};
use super::shown::Shown;
use crate::ui::below;
use crate::ui::hits::{Hits, Target};
use crate::ui::text::{clean, wrap};
use crate::ui::theme::Theme;

const TITLE: &str = "No browser could be started";
const WHAT_TO_DO: &str = "Copy the address and open it yourself:";
/// For terminals that send clicks to the program.
const WITH_MOUSE: &str = "Copy the address and open it yourself. Hold Shift to select it:";
const NO_VIEWER: &str = "The picture could not be opened";
const COPY_PATH: &str = "Copy its path and open it yourself:";
const PATH_WITH_MOUSE: &str = "Copy its path and open it yourself. Hold Shift to select it:";
/// Rows for the title, the text, the key and the blank lines.
const AROUND: usize = 5;

#[derive(Debug)]
pub(super) struct Address {
    title: &'static str,
    text: String,
    what_to_do: &'static str,
    shown: Shown,
}

impl Address {
    /// `mouse` is whether the terminal needs help to select text.
    pub fn new(address: &str, mouse: bool) -> Self {
        Self {
            title: TITLE,
            text: clean(address),
            what_to_do: if mouse { WITH_MOUSE } else { WHAT_TO_DO },
            shown: Shown::default(),
        }
    }

    /// Where a picture is that no program could show.
    pub fn of_picture(path: &str, mouse: bool) -> Self {
        Self {
            title: NO_VIEWER,
            what_to_do: if mouse { PATH_WITH_MOUSE } else { COPY_PATH },
            ..Self::new(path, mouse)
        }
    }

    pub fn takes_answers(&self, now: Timestamp) -> bool {
        self.shown.takes_answers(now)
    }

    fn rows(&self, width: u16) -> Vec<String> {
        // One column stays free on both sides.
        wrap(&self.text, usize::from(width.saturating_sub(2)))
    }

    /// The rows that it needs in a window of this width, of `most`.
    pub fn height(&self, width: u16, most: u16) -> u16 {
        let rows = self.rows(width).len() + AROUND;
        u16::try_from(rows).unwrap_or(most).min(most)
    }

    /// Over the whole width and without anything at the sides, so that a mouse selects
    /// nothing but the address.
    pub fn draw(
        &self,
        frame: &mut Frame,
        area: Rect,
        theme: Theme,
        now: Timestamp,
        waiting: usize,
        hits: &Hits,
    ) {
        self.shown.note(now);
        let mut rows = self.rows(area.width);
        rows.truncate(usize::from(area.height).saturating_sub(AROUND));
        let close = [Hint::new("Esc", "Close", Target::key(KeyCode::Esc))];
        let mut lines = vec![Line::raw(self.what_to_do), Line::default()];
        lines.extend(rows.into_iter().map(Line::raw));
        lines.push(Line::default());
        lines.push(close.iter().flat_map(|hint| hint.draw(theme)).collect());
        let last = lines.len() - 1;

        let title = match waiting {
            0 => self.title.to_string(),
            more => format!("{} ({more} more)", self.title),
        };
        let inside = below::draw_lines(frame, area, &title, theme.warning(), lines);
        if let Some(row) = inside.rows().nth(last) {
            place(hits, row, &close);
        }
    }
}
