//! The text of a comment while letters are commands, as in Vim. `Esc` leads here, and what
//! can be sent or thrown away here can be so while typing too.

use crossterm::event::{KeyCode, KeyEvent};

use super::area::VimWish;
use super::{PostSheet, PostWish};
use crate::domain::PostKind;
use crate::ui::screens::prompt::input::Input;

const NOT_TYPING: &str = "You aren't typing. Press i to type, or u to take back the last change.";
const COMMANDS: &str = "Here, :wq sends, :q closes and :q! throws away.";
const SAVING: &str = "Saving...";
const KEPT: &str = "The draft is kept. :wq or Ctrl+s sends it.";
const NOTHING_NEW: &str = "There is nothing to keep yet.";

impl PostSheet {
    /// Whether an `Esc` ends typing first. In a new comment without a word there is nothing
    /// to go through. The form for time has other fields, so there it closes at once.
    pub(super) fn can_navigate(&self) -> bool {
        let is_edit = matches!(self.page.kind, PostKind::Edit(_));
        !self.is_time() && (is_edit || !self.text.text().is_empty())
    }

    /// Whether letters go into the text of a comment, which the cursor shows.
    pub fn is_typing(&self) -> bool {
        !self.is_time() && !self.text.is_navigating()
    }

    pub(super) fn type_again(&mut self) {
        self.told = None;
        self.command = None;
        if self.text.is_navigating() {
            self.text.begin_typing();
        }
    }

    pub(super) fn on_command_key(&mut self, event: KeyEvent) -> PostWish {
        let mut meant = VimWish::Nothing;
        let wish = self.change(|sheet| meant = sheet.text.on_command_key(event));
        match meant {
            VimWish::Nothing => {}
            VimWish::Say(why) => self.told = Some(why),
            VimWish::Unknown => self.told = Some(NOT_TYPING),
            VimWish::Command => self.command = Some(Input::default()),
            VimWish::Send => return PostWish::Send,
            VimWish::Drop => return PostWish::Drop,
            VimWish::Close => return PostWish::Close,
        }
        wish
    }

    /// A key behind a `:`.
    pub(super) fn on_line_key(&mut self, event: KeyEvent) -> PostWish {
        let Some(command) = &mut self.command else {
            return PostWish::Nothing;
        };
        match event.code {
            KeyCode::Enter => {
                let typed = std::mem::take(command);
                self.command = None;
                self.run(typed.text().trim())
            }
            KeyCode::Backspace if command.text().is_empty() => {
                self.command = None;
                PostWish::Nothing
            }
            KeyCode::Esc => {
                self.command = None;
                PostWish::Nothing
            }
            _ => {
                command.on_key(event);
                PostWish::Nothing
            }
        }
    }

    /// `:w` only saves, because others read a comment as soon as it is sent.
    fn run(&mut self, command: &str) -> PostWish {
        match command {
            "" => PostWish::Nothing,
            "w" | "w!" => PostWish::Save,
            "wq" | "wq!" | "x" | "x!" => PostWish::Send,
            "q" => PostWish::Close,
            "q!" => PostWish::Drop,
            _ => {
                self.told = Some(COMMANDS);
                PostWish::Nothing
            }
        }
    }

    /// The draft is on its way to the engine.
    pub fn say_saving(&mut self) {
        self.told = Some(SAVING);
    }

    /// The engine has all of it.
    pub fn say_kept(&mut self) {
        self.told = Some(KEPT);
    }

    pub fn say_nothing_new(&mut self) {
        self.told = Some(NOTHING_NEW);
    }

    /// What became of the draft, if the user waits for that.
    pub fn note_saved(&mut self, is_kept: bool) {
        if self.told == Some(SAVING) {
            self.told = is_kept.then_some(KEPT);
        }
    }
}
