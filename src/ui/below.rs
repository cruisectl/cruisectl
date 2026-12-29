//! The place below the content, for what the user needs to see together with that.

use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use super::text::{fit, width};

/// Stands at both sides of the title.
const LINE: &str = "━";
/// Longer rows are hard to read, and a key far from its answer is hard to find.
const READING: usize = 88;
/// A card has up to three rows.
const ABOVE_LIST: u16 = 3;

/// The rows for it in a window: at most three fifths of that, counted from the last row,
/// so that a long message below it takes nothing from the content. `bottom` is where that
/// begins.
pub fn area(window: Rect, body: Rect, bottom: Rect) -> Rect {
    let most = window.height * 3 / 5;
    // The last two rows are for messages and keys in any case.
    let height = most.saturating_sub(2);
    let top = bottom.y.saturating_sub(height).max(body.y);
    Rect {
        y: top,
        height: bottom.y.saturating_sub(top),
        ..window
    }
}

/// All rows above the messages. A question may need them, because nobody can answer what
/// they haven't read.
pub fn all(window: Rect, body: Rect, bottom: Rect) -> Rect {
    Rect {
        y: body.y,
        height: bottom.y.saturating_sub(body.y),
        ..window
    }
}

/// The same for a list, which can move. The row or the card that it is about stays above it,
/// unless a long message leaves less than these `least` rows.
pub fn list(window: Rect, body: Rect, bottom: Rect, least: u16) -> Rect {
    let all = all(window, body, bottom);
    lowest(all, all.height.saturating_sub(ABOVE_LIST).max(least))
}

/// The columns for text and answers in a window of this width.
pub fn columns(width: u16) -> usize {
    // One column stays free on both sides.
    usize::from(width).saturating_sub(2).min(READING)
}

/// The rows for this many lines, with the title above them.
pub fn height(lines: usize) -> u16 {
    u16::try_from(lines + 1).unwrap_or(u16::MAX)
}

/// The last `height` rows of it, for what needs no more.
pub fn lowest(area: Rect, height: u16) -> Rect {
    let height = height.min(area.height);
    Rect {
        y: area.bottom() - height,
        height,
        ..area
    }
}

/// The room for a title at this width.
pub fn title_columns(width: u16) -> usize {
    // One line and a gap on the left, and the same at least on the right.
    usize::from(width).saturating_sub(4)
}

/// Draws the line with the title and nothing below it. `tone` says whether it asks
/// something. Returns the room for the rest.
pub fn draw(frame: &mut Frame, area: Rect, title: &str, tone: Style) -> Rect {
    frame.render_widget(Clear, area);
    let columns = usize::from(area.width);
    let title = fit(title, title_columns(area.width));
    let rest = columns.saturating_sub(width(&title) + 3);
    let line = Line::from(vec![
        Span::styled(LINE, tone),
        Span::styled(format!(" {title} "), tone),
        Span::styled(LINE.repeat(rest), tone),
    ]);
    frame.render_widget(line, Rect { height: 1, ..area });
    let below = Rect {
        y: area.y + 1,
        height: area.height.saturating_sub(1),
        ..area
    };
    below.inner(Margin::new(1, 0))
}

/// The same with these lines in it.
pub fn draw_lines(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    tone: Style,
    lines: Vec<Line>,
) -> Rect {
    let inside = draw(frame, area, title, tone);
    frame.render_widget(Paragraph::new(lines), inside);
    inside
}
