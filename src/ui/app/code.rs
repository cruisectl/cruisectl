//! Opens a file of a pull request in the user's own editor, and pictures of agents.

use super::messages::Messages;
use super::{App, Effect, Front};
use crate::domain::work::WorkId;
use crate::domain::{FileWish, FoundFile, PrId};
use crate::protocol::ToEngine;
use crate::ui::editor::Edited;
use crate::ui::text::clean;

/// A file that the engine looks for.
struct Opening {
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

/// The file that the user waits for. Only the last one counts.
#[derive(Default)]
pub(super) struct FileToOpen(Option<Opening>);

/// What the engine has found of it.
enum Found {
    Code(PrId, FoundFile),
    Picture(String),
}

impl FileToOpen {
    fn open_code(
        &mut self,
        wish: Result<FileWish, &'static str>,
        front: &mut Front,
    ) -> Vec<Effect> {
        let wish = match wish {
            Ok(wish) => Box::new(wish),
            Err(why) => {
                front.messages.inform(why);
                return Vec::new();
            }
        };
        if !front.finds_engine() {
            return Vec::new();
        }
        // The key can repeat while it is held down.
        let is_same = |opening: &Opening| match &opening.what {
            Sought::Code { wish: known, .. } => *known == wish,
            Sought::Picture { .. } => false,
        };
        if self.0.as_ref().is_some_and(is_same) {
            return Vec::new();
        }
        let ask = front.next_ask();
        self.0 = Some(Opening {
            ask,
            what: Sought::Code {
                wish: wish.clone(),
                found: None,
            },
        });
        let text = format!("Opening {} in your editor.", clean(&wish.path));
        front.messages.inform(&text);
        vec![Effect::Send(ToEngine::OpenFile { ask, wish })]
    }

    /// The engine knows where it is, and looks at it again.
    pub(super) fn open_picture(
        &mut self,
        work: WorkId,
        name: &str,
        front: &mut Front,
    ) -> Vec<Effect> {
        if !front.finds_engine() {
            return Vec::new();
        }
        let is_same = |opening: &Opening| {
            matches!(&opening.what, Sought::Picture { work: of, name: known, .. }
                if *of == work && known == name)
        };
        if self.0.as_ref().is_some_and(is_same) {
            return Vec::new();
        }
        let ask = front.next_ask();
        let name = name.to_owned();
        self.0 = Some(Opening {
            ask,
            what: Sought::Picture {
                work,
                name: name.clone(),
                path: None,
            },
        });
        front.messages.inform("Opening the picture.");
        vec![Effect::Send(ToEngine::OpenPicture { ask, work, name })]
    }

    pub(super) fn on_file(
        &mut self,
        ask: u64,
        answer: Result<FoundFile, String>,
        messages: &mut Messages,
    ) {
        match answer {
            Ok(file) => {
                if let Some(Sought::Code { found, .. }) = self.sought(ask) {
                    *found = Some(file);
                }
            }
            Err(why) => self.on_not_found(ask, &why, messages),
        }
    }

    pub(super) fn on_picture(
        &mut self,
        ask: u64,
        answer: Result<String, String>,
        messages: &mut Messages,
    ) {
        match answer {
            Ok(place) => {
                if let Some(Sought::Picture { path, .. }) = self.sought(ask) {
                    *path = Some(place);
                }
            }
            Err(why) => self.on_not_found(ask, &why, messages),
        }
    }

    fn sought(&mut self, ask: u64) -> Option<&mut Sought> {
        let opening = self.0.as_mut().filter(|x| x.ask == ask);
        opening.map(|opening| &mut opening.what)
    }

    fn on_not_found(&mut self, ask: u64, why: &str, messages: &mut Messages) {
        if self.sought(ask).is_some() {
            self.0 = None;
            messages.forget_news();
            messages.fail(why);
        }
    }

    fn take_found(&mut self, messages: &mut Messages) -> Option<Found> {
        let opening = self.0.take_if(|opening| opening.is_found())?;
        messages.forget_news();
        match opening.what {
            Sought::Code { wish, found } => Some(Found::Code(wish.pr, found?)),
            Sought::Picture { path, .. } => path.map(Found::Picture),
        }
    }

    /// Nobody answers any more.
    pub(super) fn lose_answer(&mut self) {
        self.0 = None;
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
            Some(code) => self.to_open.open_code(code, &mut self.front),
            None => self.edit_here(),
        }
    }

    pub(super) fn open_found(&mut self) -> Option<Effect> {
        match self.to_open.take_found(&mut self.front.messages)? {
            Found::Code(pr, file) => self.view_code(&pr, file),
            // It has a window of its own, so it takes no keys from this one.
            Found::Picture(path) => Some(Effect::ShowPicture(path)),
        }
    }

    /// An editor takes all keys, so it only comes while the user still waits for it.
    fn view_code(&mut self, pr: &PrId, found: FoundFile) -> Option<Effect> {
        let is_busy = !self.front.dialogs.is_empty()
            || self.prompt.is_some()
            || self.is_covered()
            || self.is_typing();
        let detail = self.detail.as_ref();
        let is_in_front = detail.is_some_and(|detail| detail.shows_changes_of(pr));
        if is_busy || !is_in_front {
            let text = "You went on, so the file wasn't opened.";
            self.front.messages.inform(text);
            return None;
        }
        self.last_click = None;
        Some(Effect::View(found))
    }

    /// The user is back from the file.
    pub fn on_viewed(&mut self, file: &FoundFile, edited: &Edited) {
        self.redraws += 1;
        if let Some(why) = &edited.why {
            self.front.messages.fail(why);
        }
        if edited.why.is_none() {
            self.say_how_settings_are(file);
        }
        if let Some(copy) = &file.copy {
            self.front.messages.inform(copy);
        }
    }
}
