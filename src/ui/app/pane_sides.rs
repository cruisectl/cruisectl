//! From typing in one pane to the pane beside it with a single key.

use crossterm::event::KeyEvent;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::App;
use super::commands::direction;
use super::hints::Hint;
use super::panes::Panes;
use crate::ui::Cmd;
use crate::ui::hits::Target;
use crate::ui::key::{Key, display};
use crate::ui::keymap::Press;
use crate::ui::layout::{Direction, PaneId, Shows};
use crate::ui::text::{fit, width};

const SIDES: [(Cmd, &str); 4] = [
    (Cmd::PaneLeft, "Left"),
    (Cmd::PaneDown, "Below"),
    (Cmd::PaneUp, "Above"),
    (Cmd::PaneRight, "Right"),
];
/// Behind the name and behind each hint.
const GAP: usize = 3;
/// A shorter name says too little, so a hint gives way to it.
const NAME: usize = 20;

impl App {
    /// Where this key leads while a program gets the others. Only keys with `Alt` do that:
    /// people type the rest.
    pub(super) fn side_while_typing(&self, event: KeyEvent) -> Option<Direction> {
        let key = Key::from_event(event).filter(|key| key.has_alt())?;
        if !self.panes.has_side_keys() {
            return None;
        }
        match self.keymap.press(&[], key) {
            Press::Run(cmd) => direction(cmd),
            _ => None,
        }
    }

    /// The panes beside the one with the focus, as far as a key leads there while typing.
    pub(super) fn side_hints(&self) -> Vec<Hint> {
        if !self.panes.has_side_keys() {
            return Vec::new();
        }
        let hint = |(cmd, side)| {
            let keys = self.alt_key_for(cmd)?;
            let pane = self.panes.beside(direction(cmd)?)?;
            // Nobody types on there, so the hint says what it is.
            let what = match self.panes.tabs.shows(pane) {
                Some(Shows::Page(_)) => "List",
                Some(Shows::Item(_)) => "Story",
                _ => side,
            };
            Some(Hint::new(keys, what, Target::Cmd(cmd)))
        };
        SIDES.into_iter().filter_map(hint).collect()
    }

    /// Whoever set a key knows that it arrives.
    fn alt_key_for(&self, cmd: Cmd) -> Option<String> {
        let mut bindings = self.keymap.bindings().iter();
        let binding = bindings.find(|binding| binding.action.cmd == cmd)?;
        if self.panes.outer.takes_alt && !binding.is_own {
            return None;
        }
        let mut keys = binding.keys.iter();
        let has_alt = |keys: &&Vec<Key>| matches!(keys[..], [key] if key.has_alt());
        keys.find(has_alt).map(|keys| display(keys))
    }

    /// Who gets the keys that the user types.
    fn typing_to(&self) -> Option<String> {
        if !self.is_typing() || self.is_pane_dead() {
            return None;
        }
        let name = match self.panes.recipients().len() {
            0 | 1 => self.pane_name(self.panes.focused()),
            count => format!("{count} sessions"),
        };
        Some(name)
    }

    /// Leaves out the last of these that would take the room from the name before them.
    pub(super) fn beside_name(&self, mut hints: Vec<Hint>) -> Vec<Hint> {
        let least = self.typing_to().map_or(0, |name| width(&name).min(NAME));
        while hints.len() > 1 && self.name_room(&hints) < least {
            hints.pop();
        }
        hints
    }

    fn name_room(&self, hints: &[Hint]) -> usize {
        // One column stays free on both sides.
        let room = usize::from(self.panes.area.get().width).saturating_sub(2);
        let hints: usize = hints.iter().map(|hint| hint.width() + GAP).sum();
        room.saturating_sub(hints + width("TYPING to "))
    }

    /// Says before the hints whom the user is typing to. Returns the rest of the row.
    pub(super) fn draw_typing_to(&self, frame: &mut Frame, area: Rect, hints: &[Hint]) -> Rect {
        let Some(name) = self.typing_to() else {
            return area;
        };
        let name = fit(&name, self.name_room(hints));
        let line = Line::from(vec![
            Span::styled("TYPING", self.theme.typing()),
            Span::raw(format!(" to {name}")),
        ]);
        let taken = u16::try_from(line.width() + GAP).unwrap_or(u16::MAX);
        frame.render_widget(line, area);
        Rect {
            x: area.x.saturating_add(taken).min(area.right()),
            width: area.width.saturating_sub(taken),
            ..area
        }
    }
}

impl Panes {
    /// Whether the keys lead to other panes while typing. A single pane leaves them to the
    /// program, and so do we where they may be an `Esc` and a letter for it.
    fn has_side_keys(&self) -> bool {
        let is_clear = self.outer.has_exact_keys || !self.outer.joins_escape;
        is_clear && self.visible().len() > 1
    }

    fn beside(&self, to: Direction) -> Option<PaneId> {
        let tab = self.tabs.current();
        let pane = tab.focus(self.space(), to).focused();
        (pane != tab.focused()).then_some(pane)
    }
}
