//! Opens a file of a pull request in the user's own editor, and pictures of agents.

use super::{App, Effect, Engine, Note};
use crate::domain::work::WorkId;
use crate::domain::{FileWish, FoundFile};
use crate::protocol::ToEngine;
use crate::ui::editor::Edited;
use crate::ui::text::clean;

/// A file that the engine looks for.
pub(super) struct Opening {
    ask: u64,
    what: Sought,
}

/// What was found is there until the next tick opens it.
enum Sought {
    Code {
        wish: Box<FileWish>,
        found: Option<FoundFile>,
    },
    Picture {
        work: WorkId,
        name: String,
        path: Option<String>,
    },
}

impl Opening {
    fn is_found(&self) -> bool {
        match &self.what {
            Sought::Code { found, .. } => found.is_some(),
            Sought::Picture { path, .. } => path.is_some(),
        }
    }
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
        let is_same = |opening: &Opening| match &opening.what {
            Sought::Code { wish: known, .. } => *known == wish,
            Sought::Picture { .. } => false,
        };
        if self.opening.as_ref().is_some_and(is_same) {
            return Vec::new();
        }
        self.last_ask += 1;
        let ask = self.last_ask;
        self.opening = Some(Opening {
            ask,
            what: Sought::Code {
                wish: wish.clone(),
                found: None,
            },
        });
        let text = format!("Opening {} in your editor.", clean(&wish.path));
        self.messages.inform(&text);
        vec![Effect::Send(ToEngine::OpenFile { ask, wish })]
    }

    /// The engine knows where it is, and looks at it again.
    pub(super) fn open_picture(&mut self, work: WorkId, name: &str) -> Vec<Effect> {
        if self.engine != Engine::Connected {
            self.note = Some(Note::NoEngine);
            return Vec::new();
        }
        let is_same = |opening: &Opening| {
            matches!(&opening.what, Sought::Picture { work: of, name: known, .. }
                if *of == work && known == name)
        };
        if self.opening.as_ref().is_some_and(is_same) {
            return Vec::new();
        }
        self.last_ask += 1;
        let ask = self.last_ask;
        let name = name.to_owned();
        self.opening = Some(Opening {
            ask,
            what: Sought::Picture {
                work,
                name: name.clone(),
                path: None,
            },
        });
        self.messages.inform("Opening the picture.");
        vec![Effect::Send(ToEngine::OpenPicture { ask, work, name })]
    }

    pub(super) fn on_file(&mut self, ask: u64, answer: Result<FoundFile, String>) {
        match answer {
            Ok(file) => {
                if let Some(Sought::Code { found, .. }) = self.sought(ask) {
                    *found = Some(file);
                }
            }
            Err(why) => self.on_not_found(ask, &why),
        }
    }

    pub(super) fn on_picture(&mut self, ask: u64, answer: Result<String, String>) {
        match answer {
            Ok(place) => {
                if let Some(Sought::Picture { path, .. }) = self.sought(ask) {
                    *path = Some(place);
                }
            }
            Err(why) => self.on_not_found(ask, &why),
        }
    }

    fn sought(&mut self, ask: u64) -> Option<&mut Sought> {
        let opening = self.opening.as_mut().filter(|x| x.ask == ask);
        opening.map(|opening| &mut opening.what)
    }

    fn on_not_found(&mut self, ask: u64, why: &str) {
        if self.sought(ask).is_some() {
            self.opening = None;
            self.messages.forget_news();
            self.messages.fail(why);
        }
    }

    pub(super) fn open_found(&mut self) -> Option<Effect> {
        let opening = self.opening.take_if(|opening| opening.is_found())?;
        self.messages.forget_news();
        match opening.what {
            Sought::Code { wish, found } => self.view_code(&wish, found?),
            // It has a window of its own, so it takes no keys from this one.
            Sought::Picture { path, .. } => path.map(Effect::ShowPicture),
        }
    }

    /// An editor takes all keys, so it only comes while the user still waits for it.
    fn view_code(&mut self, wish: &FileWish, found: FoundFile) -> Option<Effect> {
        let is_busy = !self.dialogs.is_empty()
            || self.prompt.is_some()
            || self.is_covered()
            || self.is_typing();
        let detail = self.detail.as_ref();
        let is_in_front = detail.is_some_and(|detail| detail.shows_changes_of(&wish.pr));
        if is_busy || !is_in_front {
            let text = "You went on, so the file wasn't opened.";
            self.messages.inform(text);
            return None;
        }
        self.last_click = None;
        Some(Effect::View(found))
    }

    /// The user is back from the file.
    pub fn on_viewed(&mut self, file: &FoundFile, edited: &Edited) {
        self.redraws += 1;
        if let Some(why) = &edited.why {
            self.messages.fail(why);
        }
        if edited.why.is_none() {
            self.say_how_settings_are(file);
        }
        if let Some(copy) = &file.copy {
            self.messages.inform(copy);
        }
    }
}
