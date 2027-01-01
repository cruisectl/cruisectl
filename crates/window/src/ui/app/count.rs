//! A number before a key, as in Neovim: `7j` moves down seven times.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::{SignedDuration, Timestamp};

use super::tab_bar::OPEN_ALREADY;
use super::{App, Effect};
use crate::ui::command::Cmd;
use crate::ui::keymap::Press;

/// Longer lists than that are left with `G`.
const MOST: usize = 999;
/// The same for a line that is typed as a command, which long changes can have.
const MOST_TYPED: usize = 9_999;
/// How long after a digit the `g` of a `gt` can still belong to it.
const SOON: SignedDuration = SignedDuration::from_secs(1);

impl App {
    /// Takes a digit as part of a number. Where a digit has a meaning of its own,
    /// it keeps that, unless a number has begun already.
    pub(super) fn takes_digit(&mut self, event: KeyEvent) -> bool {
        let KeyCode::Char(key) = event.code else {
            return false;
        };
        let digit = key.to_digit(10).and_then(|digit| digit.try_into().ok());
        let Some(digit): Option<usize> = digit else {
            return false;
        };
        // On some keyboards, digits need Shift.
        let others = event.modifiers.difference(KeyModifiers::SHIFT);
        let is_free = others.is_empty() && self.pending.is_empty();
        let begins = digit > 0 && self.is_number_free(event);
        if !is_free || (self.count.is_none() && !begins) {
            return false;
        }
        let count = self.count.unwrap_or_default();
        self.count = Some(count.saturating_mul(10).saturating_add(digit).min(MOST));
        true
    }

    /// In an open story, digits choose its tabs, so there are no numbers there.
    fn is_number_free(&self, event: KeyEvent) -> bool {
        let press = self.press(&[], event);
        !self.has_story_tabs() && matches!(press, Press::Nothing | Press::Run(Cmd::Tab(_)))
    }

    /// Runs a command as often as the number before it says. Only moving can be
    /// repeated: everything else happens once, so that a number typed by
    /// accident changes nothing more in Jira.
    pub(super) fn run_counted(&mut self, cmd: Cmd) -> Vec<Effect> {
        let count = self.count.take();
        if let Cmd::Show(id) = cmd
            && self.is_in_front(id)
        {
            self.front.messages.inform(OPEN_ALREADY);
            return Vec::new();
        }
        let Some(count) = count else {
            return self.run(cmd);
        };
        match cmd {
            // Only the number is taken back.
            Cmd::Back => Vec::new(),
            // As in Neovim, the number is the line to go to.
            Cmd::Top | Cmd::Bottom => {
                let effects = self.run(Cmd::Top);
                let down = self.repeat(Cmd::MoveDown, count.saturating_sub(1));
                effects.into_iter().chain(down).collect()
            }
            // As in Neovim, the number is the tab to go to.
            Cmd::NextTab if self.run_on_tab_bar(cmd, Some(count)) => Vec::new(),
            // As in Neovim, this many cells.
            Cmd::Pane(cmd) if !self.is_covered() => self.run_on_panes(cmd, Some(count)),
            cmd if is_move(cmd) => self.repeat(cmd, count),
            cmd => self.run(cmd),
        }
    }

    /// The digit in `3gt` opens the tab of a story by itself. The rest of it, which begins soon
    /// after it, must not lead on to the next one, so it is that tab again.
    pub(super) fn with_chosen_tab(&mut self, cmd: Cmd, is_sequence: bool, now: Timestamp) -> Cmd {
        let chosen = self.way.chosen_tab.take();
        if !self.has_story_tabs() {
            return cmd;
        }
        match (cmd, chosen) {
            (Cmd::Tab(_), _) => self.way.chosen_tab = Some((cmd, now)),
            (Cmd::NextTab, Some((tab, _))) if is_sequence => return tab,
            _ => {}
        }
        cmd
    }

    /// For the first key of a sequence: a digit from long before doesn't belong to it.
    pub(super) fn forget_old_tab(&mut self, now: Timestamp) {
        let is_soon = |at| (SignedDuration::ZERO..=SOON).contains(&now.duration_since(at));
        self.way.chosen_tab = self.way.chosen_tab.take().filter(|(_, at)| is_soon(*at));
    }

    /// Goes to this line of what is in front, or to the last one.
    pub(super) fn go_to_line(&mut self, line: Option<usize>) -> Vec<Effect> {
        let Some(line) = line.filter(|line| *line <= MOST_TYPED) else {
            return self.run(Cmd::Bottom);
        };
        self.count = Some(line);
        self.run_counted(Cmd::Bottom)
    }

    pub(super) fn move_lines(&mut self, cmd: Cmd, lines: usize) -> Vec<Effect> {
        self.repeat(cmd, lines.min(MOST_TYPED))
    }

    fn repeat(&mut self, cmd: Cmd, count: usize) -> Vec<Effect> {
        (0..count).flat_map(|_| self.run(cmd)).collect()
    }

    /// Forgets the start of a sequence and the number before it.
    pub(super) fn forget_keys(&mut self) {
        self.pending.clear();
        self.count = None;
    }
}

fn is_move(cmd: Cmd) -> bool {
    matches!(
        cmd,
        Cmd::MoveLeft
            | Cmd::MoveDown
            | Cmd::MoveUp
            | Cmd::MoveRight
            | Cmd::HalfDown
            | Cmd::HalfUp
            | Cmd::PageDown
            | Cmd::PageUp
            | Cmd::ScrollDown
            | Cmd::ScrollUp
            | Cmd::NextBlock
            | Cmd::PreviousBlock
            | Cmd::NextMatch
            | Cmd::PreviousMatch
            | Cmd::NextChange
            | Cmd::PreviousChange
            | Cmd::PreviousTab
            | Cmd::WayBack
            | Cmd::WayForward
    )
}
