//! How the text field looks in every form that has one.

use std::ops::Range;

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::Line;

use super::Area;
use crate::ui::hits::{Hits, Target};
use crate::ui::text::fit;
use crate::ui::theme::Theme;

/// What a form still needs to know of the text that it has drawn.
#[derive(Debug)]
pub(in crate::ui) struct DrawnText {
    /// Where the cursor is, for the form if it has the keys here.
    pub cursor: Position,
    /// Of all rows, those that fit.
    pub visible: Range<usize>,
    pub rows: usize,
}

impl Area {
    /// Draws the visible rows, or `empty` if there is no text. `target` is what a click on a
    /// row means, with the last column that it can hit.
    pub fn draw(
        &self,
        frame: &mut Frame,
        area: Rect,
        empty: &str,
        (theme, hits): (Theme, &Hits),
        target: impl Fn(usize, usize) -> Target,
    ) -> DrawnText {
        // The cursor behind the last letter needs a column too.
        let columns = usize::from(area.width).saturating_sub(1);
        let visible = self.view(columns, usize::from(area.height));
        let rows = self.rows();
        hits.add(area, target(rows.len().saturating_sub(1), columns));
        if self.text.is_empty() {
            frame.render_widget(Line::styled(fit(empty, columns), theme.dim()), area);
        }
        for (at, row) in visible.clone().zip(area.rows()) {
            frame.render_widget(Line::raw(self.shown(&rows[at])), row);
            hits.add(row, target(at, columns));
        }
        let place = self.place();
        let to_u16 = |number: usize| u16::try_from(number).unwrap_or(0);
        let x = area.x + to_u16(place.column);
        let y = area.y + to_u16(place.row.saturating_sub(visible.start));
        DrawnText {
            cursor: Position::new(x.min(area.right().saturating_sub(1)), y),
            visible,
            rows: rows.len(),
        }
    }
}
