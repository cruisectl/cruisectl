//! The commands for the local models that suit this computer.

use super::{App, Effect, Engine, Note};
use crate::domain::Subject;
use crate::ui::screens::Screen;
use crate::ui::{Cmd, ScreenId};

pub(super) const LOOKING_AGAIN: &str = "Looking at this computer again.";
const LOOKS_ALREADY: &str = "cruisectl looks at this computer already.";

impl App {
    /// The open list, if nothing lies on top of it.
    fn list_of_models(&self) -> Option<&dyn Screen> {
        if self.help.is_some() || !self.is_on(ScreenId::Models) {
            return None;
        }
        Some(&*self.pages.get(self.open)?.screen)
    }

    pub(super) fn name_in_models(&self, cmd: Cmd) -> Option<&'static str> {
        self.list_of_models()?.name_of(cmd)
    }

    /// Why the command has no use there now.
    pub(super) fn not_in_models(&self, cmd: Cmd) -> Option<&'static str> {
        self.list_of_models()?;
        (cmd == Cmd::Copy).then_some("no model is chosen")
    }

    /// `None` if the screen can do it by itself.
    pub(super) fn run_on_models(&mut self, cmd: Cmd) -> Option<Vec<Effect>> {
        self.list_of_models()?;
        if cmd != Cmd::Reload {
            return None;
        }
        let at = Subject::LocalModels;
        if self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
        } else if self.looks.awaited() == Some(&at) {
            self.messages.inform(LOOKS_ALREADY);
        } else {
            self.looks.read_again(&at);
            self.messages.inform(LOOKING_AGAIN);
        }
        Some(Vec::new())
    }
}
