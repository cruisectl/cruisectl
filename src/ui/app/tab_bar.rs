//! The screens in the row at the top, which `Tab` and `gt` go along. Above an open story,
//! its tabs are there instead, and the story takes these keys itself.

use super::App;
use crate::ui::screens::Page;
use crate::ui::{Cmd, ScreenId};

pub(super) const OPEN_ALREADY: &str = "This screen is open already.";

impl App {
    /// `false` if the command is for something else.
    pub(super) fn run_on_tab_bar(&mut self, cmd: Cmd) -> bool {
        let has_tabs = self.has_story_tabs();
        if has_tabs || !matches!(cmd, Cmd::Tab(_) | Cmd::NextTab | Cmd::PreviousTab) {
            return false;
        }
        let screens: Vec<(usize, ScreenId)> = self
            .screens_at_top()
            .map(|(index, page)| (index, page.id))
            .collect();
        let count = screens.len();
        let open = screens.iter().position(|(index, _)| *index == self.open);
        let open = open.unwrap_or_default();
        let wanted = match cmd {
            Cmd::Tab(number) => usize::from(number).checked_sub(1),
            Cmd::NextTab => Some((open + 1) % count.max(1)),
            _ => Some((open + count.saturating_sub(1)) % count.max(1)),
        };
        match wanted.and_then(|wanted| screens.get(wanted)) {
            Some((_, id)) if self.is_in_front(*id) => self.messages.inform(OPEN_ALREADY),
            Some((_, id)) => self.show(*id),
            None => {
                let text = format!("There are {count} screens at the top.");
                self.messages.inform(&text);
            }
        }
        true
    }

    /// The help covers them.
    pub(super) fn has_story_tabs(&self) -> bool {
        self.detail.is_some() && self.help.is_none()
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
            | ScreenId::PutAside
            | ScreenId::Repos => false,
            _ => true,
        };
        self.pages.iter().enumerate().filter(is_shown)
    }
}
