//! What stands above a list: what to know about all of it.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use crate::ui::text::wrapped;

/// Draws these lines, and returns what is left below. That is at least half of the area,
/// however long a reason is.
pub fn draw_above(frame: &mut Frame, area: Rect, lines: Vec<Line>) -> Rect {
    let height = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let height = height.min(area.height / 2);
    let [top, rest] =
        Layout::vertical([Constraint::Length(height), Constraint::Fill(1)]).areas(area);
    frame.render_widget(Paragraph::new(lines), top);
    rest
}

/// The same for whole texts, with an empty row below them. Without any, nothing is drawn.
pub fn draw_texts_above(frame: &mut Frame, area: Rect, texts: Vec<(String, Style)>) -> Rect {
    let columns = usize::from(area.width);
    let texts = texts.into_iter();
    let mut lines: Vec<Line> = texts
        .flat_map(|(text, style)| wrapped(&text, columns, style))
        .collect();
    if !lines.is_empty() {
        lines.push(Line::default());
    }
    draw_above(frame, area, lines)
}
