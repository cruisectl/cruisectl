//! What a question says about a key that did nothing. It stands in the row above the
//! answers, which is blank otherwise.

use crossterm::event::KeyEvent;
use ratatui::text::Line;

use super::hints::Hint;
use crate::ui::key::{Key, display};
use crate::ui::signs::LOOK;
use crate::ui::theme::Theme;

/// For a click, whose place showed something else before.
pub(super) const CLICK: &str = "That click came too soon. Click again.";
pub(super) const WHEEL: &str = "The wheel turned too soon. Turn it again.";
/// For a letter of a text.
pub(super) const LETTER: &str = "That key came too soon. Type it again.";

/// Somebody who pressed it for what the screen showed before learns that it wasn't taken.
pub(super) fn too_soon(event: KeyEvent) -> String {
    let key = Key::from_event(event).map(|key| display(&[key]));
    let key = key.unwrap_or_else(|| "it".into());
    format!("That key came too soon. Press {key} again.")
}

/// It isn't one of these.
pub(super) fn others(hints: &[Hint]) -> String {
    // Some hints name two keys.
    let keys = hints.iter().flat_map(|hint| hint.keys.split(' '));
    let keys: Vec<&str> = keys.collect();
    match keys.split_last() {
        Some((last, [])) => format!("Press {last}."),
        Some((last, before)) => format!("Press {} or {last}.", before.join(", ")),
        None => String::new(),
    }
}

pub(super) fn row(note: Option<&str>, theme: Theme) -> Line<'static> {
    note.map_or_else(Line::default, |note| {
        Line::styled(format!("{LOOK} {note}"), theme.warning())
    })
}
