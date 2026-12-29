//! What the keys do in the numbers, which stand in no other list.

use super::App;
use crate::ui::screens::Screen;
use crate::ui::{Cmd, ScreenId};

impl App {
    /// The open numbers, if no story lies on top of them.
    fn open_numbers(&self) -> Option<&dyn Screen> {
        if self.detail.is_some() {
            return None;
        }
        let page = self.pages.get(self.open)?;
        (page.id == ScreenId::Numbers).then_some(&*page.screen)
    }

    pub(super) fn name_in_numbers(&self, cmd: Cmd) -> Option<&'static str> {
        self.open_numbers()?.name_of(cmd)
    }

    /// Whether `Tab` leads anywhere, too.
    pub(super) fn has_months(&self) -> bool {
        let screen = self.open_numbers().zip(self.snapshot.as_ref());
        screen.is_some_and(|(screen, s)| {
            let available = screen.available(s);
            [Cmd::MoveLeft, Cmd::MoveRight]
                .iter()
                .any(|cmd| available.contains(cmd))
        })
    }

    /// Why there is no other month to go to.
    pub(super) fn not_in_numbers(&self, cmd: Cmd) -> Option<&'static str> {
        self.open_numbers()?;
        Some(match cmd {
            Cmd::MoveLeft | Cmd::MoveRight | Cmd::NextTab | Cmd::PreviousTab
                if !self.has_months() =>
            {
                "no month has numbers yet"
            }
            Cmd::MoveLeft => "this is the first month",
            Cmd::MoveRight => "there is nothing later",
            _ => return None,
        })
    }
}
