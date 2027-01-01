//! What the user hears once after the first setup: what they can do now.

use std::cell::Cell;

use jiff::Timestamp;

use super::App;
use super::hints::Hint;
use super::news::is_soon;
use crate::domain::Snapshot;
use crate::ui::Cmd;
use crate::ui::screens::{GITHUB, misses};

/// Waits until the stories are there and nothing else is to be said.
#[derive(Default)]
pub(super) struct FirstTip {
    /// `None` if there was no first setup, or the user has seen the tip.
    after: Option<FirstSetup>,
    shown: Cell<Option<ShownTip>>,
}

/// The tip that was drawn last.
#[derive(Clone, Copy)]
struct ShownTip {
    cmd: Cmd,
    /// `None` while something else covers it.
    since: Option<Timestamp>,
}

impl ShownTip {
    /// Whether this one says something new after the other. The one about the agent and the one
    /// about the menu take turns as the cursor moves.
    fn is_news_after(self, other: Self) -> bool {
        let follows_cursor = |tip: Self| matches!(tip.cmd, Cmd::StartAgent | Cmd::Menu);
        self.cmd != other.cmd && !(follows_cursor(self) && follows_cursor(other))
    }
}

/// What the UI can't see in its data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirstSetup {
    /// Whether an agent may work on a repo.
    pub has_agents: bool,
}

/// What is so, and what to do about it.
pub(super) struct Tip {
    pub text: &'static str,
    pub hint: Hint,
}

impl FirstTip {
    /// Something else covers it. Its time begins once nothing does.
    pub fn is_covered(&self) {
        let shown = self.shown.get();
        self.shown
            .set(shown.map(|tip| ShownTip { since: None, ..tip }));
    }

    /// The user pressed or clicked something, maybe before they could read it.
    pub fn on_input(&mut self, now: Timestamp) {
        let since = self.shown.get().and_then(|tip| tip.since);
        if since.is_some_and(|since| !is_soon(since, now)) {
            self.after = None;
        }
    }

    /// Whoever does what it says needs it no more, also if they went through the menu.
    pub fn on_command(&mut self, cmd: Cmd) {
        if self.shown.get().is_some_and(|tip| tip.cmd == cmd) {
            self.after = None;
        }
    }
}

impl App {
    /// For the window that opens right after the setup that brought the first stories.
    #[must_use]
    pub fn with_first_setup(mut self, after: Option<FirstSetup>) -> Self {
        self.front.messages.tip.after = after;
        self
    }

    /// Call this only to draw it, because it counts as seen.
    pub(super) fn first_tip(&self) -> Option<Tip> {
        let is_free = self.front.dialogs.is_empty() && !self.is_covered() && !self.is_typing();
        let tip = self.front.messages.tip.after.filter(|_| is_free);
        let tip = tip.and_then(|after| self.find_tip(after));
        let Some((tip, cmd)) = tip else {
            self.front.messages.tip.is_covered();
            return None;
        };
        let mut shown = ShownTip { cmd, since: None };
        let before = self.front.messages.tip.shown.get();
        let before = before.filter(|before| !shown.is_news_after(*before));
        let since = before.and_then(|before| before.since);
        shown.since = Some(since.unwrap_or(self.drawn_at.get()));
        self.front.messages.tip.shown.set(Some(shown));
        Some(tip)
    }

    /// The first one that fits and that the user can do now.
    fn find_tip(&self, after: FirstSetup) -> Option<(Tip, Cmd)> {
        let has_come = |s: &&Snapshot| s.synced_at.is_some();
        let snapshot = self.snapshot.as_ref().filter(has_come)?;
        let is_empty = snapshot.stories.is_empty();
        let mut problems = snapshot.problems.iter();
        let has_no_github = problems.any(|problem| misses(problem, GITHUB));
        let tips = [
            (
                is_empty,
                "There are no stories yet.",
                Cmd::NewStory,
                "Write one",
            ),
            (
                has_no_github,
                "GitHub isn't connected yet.",
                Cmd::Connect,
                "Connect GitHub",
            ),
            (
                after.has_agents,
                "You have allowed an agent.",
                Cmd::StartAgent,
                "Start it on this story",
            ),
            (
                true,
                "The setup is done.",
                Cmd::Menu,
                "Menu of everything you can do",
            ),
        ];
        let offers = self.offers();
        let fits = tips.into_iter().filter(|(fits, ..)| *fits);
        // The menu always opens, so nobody ever asks why it doesn't.
        let is_possible = |cmd| cmd == Cmd::Menu || self.why_not(cmd, &offers).is_none();
        let mut possible = fits.filter(|(_, _, cmd, _)| is_possible(*cmd));
        possible.find_map(|(_, text, cmd, what)| {
            let hint = Hint::new(self.keys_or_command(cmd)?, what, self.offer(cmd));
            Some((Tip { text, hint }, cmd))
        })
    }
}
