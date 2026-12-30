//! The screens in the row at the top, which `Tab` and `gt` go along. Above an open story,
//! its tabs are there instead, and the story takes these keys itself.

use super::App;
use crate::ui::screens::Page;
use crate::ui::{Cmd, ScreenId};

pub(super) const OPEN_ALREADY: &str = "This screen is open already.";

impl App {
    /// `number` is the one before the key, which names the screen. `false` if the command is for
    /// something else.
    pub(super) fn run_on_tab_bar(&mut self, cmd: Cmd, number: Option<usize>) -> bool {
        let is_for_other = self.has_keys_for_page() || self.has_story_tabs();
        if is_for_other || !matches!(cmd, Cmd::NextTab | Cmd::PreviousTab) {
            return false;
        }
        let screens: Vec<(usize, ScreenId)> = self
            .screens_at_top()
            .map(|(index, page)| (index, page.id))
            .collect();
        let count = screens.len();
        let open = screens.iter().position(|(index, _)| *index == self.open);
        let open = open.unwrap_or_default();
        let wanted = match (number, cmd) {
            (Some(number), _) => number.saturating_sub(1),
            (None, Cmd::NextTab) => (open + 1) % count.max(1),
            (None, _) => (open + count.saturating_sub(1)) % count.max(1),
        };
        match screens.get(wanted) {
            Some((_, id)) if self.is_in_front(*id) => self.front.messages.inform(OPEN_ALREADY),
            Some((_, id)) => self.show(*id),
            None => {
                let text = format!("There are {count} screens at the top.");
                self.front.messages.inform(&text);
            }
        }
        true
    }

    /// The help or a page can cover them.
    pub(super) fn has_story_tabs(&self) -> bool {
        self.detail.is_some() && !self.is_covered()
    }

    /// With their index in the pages.
    pub(super) fn screens_at_top(&self) -> impl Iterator<Item = (usize, &Page)> {
        let works = self.snapshot.as_ref().and_then(|s| s.works.as_ref());
        let has_works = works.is_some_and(|works| !works.is_empty());
        // Most of the time, nobody has to know that these exist.
        let is_shown = move |(index, page): &(usize, &Page)| match page.id {
            _ if *index == self.open => true,
            ScreenId::Queue => has_works,
            ScreenId::Report
            | ScreenId::Slides
            | ScreenId::Noticed
            | ScreenId::Numbers
            | ScreenId::PutAside
            | ScreenId::Repos
            | ScreenId::Rules => false,
            _ => true,
        };
        self.pages.iter().enumerate().filter(is_shown)
    }
}
