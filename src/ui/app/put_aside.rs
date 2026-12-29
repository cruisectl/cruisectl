//! What can be done with work that was put aside.

use super::{App, Effect};
use crate::ui::screens::put_aside::page;
use crate::ui::{Cmd, ScreenId};

impl App {
    /// `None` if the command isn't about an entry of this list.
    pub(super) fn run_on_put_aside(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        if cmd != Cmd::Open || self.detail.is_some() {
            return None;
        }
        let page = self.pages.get(self.open)?;
        let screen = (page.id == ScreenId::PutAside).then_some(&page.screen)?;
        let entry = screen.put_aside()?;
        Some(self.show_form(page::open(entry), None))
    }
}
