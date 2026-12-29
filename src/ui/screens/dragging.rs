//! What a story becomes that the mouse drops somewhere on a screen, and the marks: at the
//! pointer, at the place where the story came from and at the one where it would go. None
//! of them moves anything else, so that the place under the pointer stays the same.

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::Span;
use ratatui::widgets::Clear;

use crate::domain::{Action, Snapshot, StoryKey};
use crate::ui::hits::{Hits, Pane};
use crate::ui::signs;
use crate::ui::text::{clean, fit, width};
use crate::ui::theme::Theme;

/// A story that the pointer holds, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    pub key: StoryKey,
    pub at: Position,
}

/// What a drop does, in words for the user.
#[derive(Debug, Clone, PartialEq)]
pub enum Landing {
    /// Sends what the key for the same change would send.
    Sends(Action, String),
    /// Nothing, for the reason that the key would give.
    Refused(String),
    /// Nothing, and nobody has to be told why after the drop.
    Nothing(String),
}

impl Landing {
    pub fn text(&self) -> &str {
        match self {
            Self::Sends(_, text) | Self::Refused(text) | Self::Nothing(text) => text,
        }
    }

    /// Whether to mark the place, and whether the story can go there.
    pub fn mark(&self) -> Option<bool> {
        match self {
            Self::Sends(..) => Some(true),
            Self::Refused(_) => Some(false),
            Self::Nothing(_) => None,
        }
    }
}

/// What scrolls while the pointer rests at an edge, and how far with each step.
#[derive(Debug, Clone, PartialEq)]
pub enum Drift {
    Rows(Pane, isize),
    /// Whole columns of the board.
    Columns(isize),
}

/// A screen whose stories can be dragged. The app follows the pointer, and the
/// screen knows what lies under it.
pub trait Drags {
    /// Marks from now on where this would land, or nothing any more.
    fn hold(&self, held: Option<Held>);

    /// Whether the story is still on this screen.
    fn has(&self, key: &StoryKey, s: &Snapshot) -> bool;

    /// What a drop would do now. `hits` are those of the last frame, so the user
    /// knows the place.
    fn landing(&self, held: &Held, hits: &Hits, s: &Snapshot) -> Landing;

    /// This drop is on its way to the engine.
    fn on_drop(&self, _action: &Action, _s: &Snapshot) {}

    /// What to scroll to show what is behind the edge at the pointer.
    fn pull(&self, _held: &Held, _s: &Snapshot) -> Option<Drift> {
        None
    }

    /// Brings other columns into view with the next frame.
    fn turn_columns(&self, _step: isize) {}
}

/// Such as ` Here `, for a place whose text may be covered.
fn sign(goes: bool, theme: Theme) -> Span<'static> {
    if goes {
        Span::styled(" Here ", theme.selected())
    } else {
        Span::styled(" Not here ", theme.warning())
    }
}

/// Call this before something is drawn in the middle of a row. A terminal shows a wide
/// character whole or not at all, so it would leave out the first cell behind half of one.
fn end_text_before(frame: &mut Frame, place: Rect) {
    let Some(x) = place.x.checked_sub(1) else {
        return;
    };
    let cell = frame.buffer_mut().cell_mut((x, place.y));
    if let Some(cell) = cell.filter(|cell| width(cell.symbol()) > 1) {
        cell.set_symbol(" ");
    }
}

/// The story in the hand of the user, and what a drop does. It is drawn beside the pointer
/// and never in the row `taken`, where the mark of the place is.
pub fn draw_label(
    frame: &mut Frame,
    area: Rect,
    (held, landing): (&Held, &Landing),
    taken: Option<u16>,
    theme: Theme,
) {
    let key = clean(&held.key.0);
    let (text, style) = match landing {
        Landing::Sends(_, text) => (text.trim_end_matches('.').into(), theme.selected()),
        Landing::Refused(_) => {
            let text = format!("{} {key} can't go here", signs::FAILED);
            (text, theme.warning().bold().reversed())
        }
        Landing::Nothing(_) => (key, theme.selected()),
    };
    if area.is_empty() {
        return;
    }
    let text = format!(
        " {} ",
        fit(&text, usize::from(area.width.saturating_sub(2)))
    );
    let room = cells(width(&text)).min(area.width);
    let at = held.at.y.clamp(area.y, area.bottom() - 1);
    let rows = [at + 1, at.saturating_sub(1), at + 2, at.saturating_sub(2)];
    let is_free = |y: &u16| area.rows().any(|row| row.y == *y) && *y != at && Some(*y) != taken;
    let Some(y) = rows.into_iter().find(is_free) else {
        return;
    };
    let place = Rect {
        x: (held.at.x + 2).clamp(area.x, area.right() - room),
        y,
        width: room,
        height: 1,
    };
    end_text_before(frame, place);
    frame.render_widget(Clear, place);
    frame.render_widget(Span::styled(text, style), place);
}

/// The place where a held story came from. The sign takes the first cell of each row.
pub fn mark_origin(frame: &mut Frame, place: Rect, theme: Theme) {
    let buffer = frame.buffer_mut();
    buffer.set_style(place, theme.dim().not_bold());
    for row in place.rows().filter(|row| !row.is_empty()) {
        buffer[(row.x, row.y)]
            .set_symbol(signs::HELD)
            .set_style(theme.here());
    }
}

/// Colors the row and covers its end with the sign.
pub fn mark_end(frame: &mut Frame, row: Rect, goes: bool, theme: Theme) {
    let sign = sign(goes, theme);
    let room = cells(width(&sign.content)).min(row.width);
    let style = if goes {
        theme.here().underlined()
    } else {
        theme.warning()
    };
    frame.buffer_mut().set_style(row, style);
    let end = Rect {
        x: row.right() - room,
        width: room,
        ..row
    };
    end_text_before(frame, end);
    frame.render_widget(sign, end);
}

/// Turns the row into a line with the sign in it, and with where to look if the place itself
/// isn't in view, such as `further down`.
pub fn mark_line(frame: &mut Frame, row: Rect, goes: bool, further: Option<&str>, theme: Theme) {
    let (symbol, style) = if goes {
        ("═", theme.here())
    } else {
        ("╌", theme.warning())
    };
    let line = symbol.repeat(usize::from(row.width));
    frame.render_widget(Span::styled(line, style), row);
    let sign = sign(goes, theme);
    let part = Rect {
        x: row.x + 1,
        width: row.width.saturating_sub(2),
        ..row
    };
    let text = match further {
        Some(further) => format!("{}, {further} ", sign.content.trim_end()),
        None => sign.content.to_string(),
    };
    let text = fit(&text, usize::from(part.width));
    frame.render_widget(Span::styled(text, sign.style), part.intersection(row));
}

/// `-1` or `1` if the pointer is at the first or last row of a view that goes on there.
pub fn edge(y: u16, rows: Rect, (is_cut_above, is_cut_below): (bool, bool)) -> Option<isize> {
    if is_cut_above && y <= rows.y {
        Some(-1)
    } else {
        (is_cut_below && y + 1 >= rows.bottom()).then_some(1)
    }
}

fn cells(count: usize) -> u16 {
    u16::try_from(count).unwrap_or(u16::MAX)
}
