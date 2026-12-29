//! Opens a file of a pull request in the user's own editor.

use super::settings::ONCE_SAVED;
use super::{App, Effect, Engine, Note};
use crate::domain::{FileWish, FoundFile};
use crate::protocol::ToEngine;
use crate::ui::editor::Edited;
use crate::ui::text::clean;

/// A file that the engine looks for.
pub(super) struct Opening {
    ask: u64,
    wish: Box<FileWish>,
    /// Once it's there. The next tick opens it.
    found: Option<FoundFile>,
}

impl App {
    pub(super) fn code_at_cursor(&self) -> Option<Result<FileWish, &'static str>> {
        self.detail
            .as_ref()?
            .code_at_cursor(self.snapshot.as_ref()?)
    }

    /// Opens the code in the changes, and everywhere else the form for the story.
    pub(super) fn edit_at_cursor(&mut self) -> Vec<Effect> {
        match self.code_at_cursor() {
            Some(code) => self.open_code(code),
            None => self.edit_here(),
        }
    }

    fn open_code(&mut self, wish: Result<FileWish, &'static str>) -> Vec<Effect> {
        let wish = match wish {
            Ok(wish) => Box::new(wish),
            Err(why) => {
                self.messages.inform(why);
                return Vec::new();
            }
        };
        if self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
            return Vec::new();
        }
        // The key can repeat while it is held down.
        let is_same = |opening: &Opening| opening.wish == wish;
        if self.opening.as_ref().is_some_and(is_same) {
            return Vec::new();
        }
        self.last_ask += 1;
        let ask = self.last_ask;
        self.opening = Some(Opening {
            ask,
            wish: wish.clone(),
            found: None,
        });
        let text = format!("Opening {} in your editor.", clean(&wish.path));
        self.messages.inform(&text);
        vec![Effect::Send(ToEngine::OpenFile { ask, wish })]
    }

    pub(super) fn on_file(&mut self, ask: u64, answer: Result<FoundFile, String>) {
        let Some(opening) = self.opening.as_mut().filter(|x| x.ask == ask) else {
            return;
        };
        match answer {
            Ok(found) => opening.found = Some(found),
            Err(why) => {
                self.opening = None;
                self.messages.forget_news();
                self.messages.fail(&why);
            }
        }
    }

    /// An editor takes all keys, so it only comes while the user still waits for it.
    pub(super) fn view_code(&mut self) -> Option<Effect> {
        let opening = self.opening.take_if(|opening| opening.found.is_some())?;
        let is_busy = !self.dialogs.is_empty()
            || self.prompt.is_some()
            || self.help.is_some()
            || self.is_typing();
        let detail = self.detail.as_ref();
        let is_in_front = detail.is_some_and(|detail| detail.shows_changes_of(&opening.wish.pr));
        self.messages.forget_news();
        if is_busy || !is_in_front {
            let text = "You went on, so the file wasn't opened.";
            self.messages.inform(text);
            return None;
        }
        self.last_click = None;
        opening.found.map(Effect::View)
    }

    /// The user is back from the file.
    pub fn on_viewed(&mut self, file: &FoundFile, edited: &Edited) {
        self.redraws += 1;
        if let Some(why) = &edited.why {
            self.messages.fail(why);
        }
        if edited.why.is_none() && self.is_settings_file(file) {
            self.messages.inform(ONCE_SAVED);
        }
        if let Some(copy) = &file.copy {
            self.messages.inform(copy);
        }
    }
}
