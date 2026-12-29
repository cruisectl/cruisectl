//! The text of a comment while letters are commands, as in Vim. `Esc` leads here, and what
//! can be sent or thrown away here can be so while typing too.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::area::VimWish;
use super::{PostSheet, PostWish};
use crate::domain::PostKind;
use crate::ui::screens::prompt::input::Input;

const NOT_TYPING: &str = "You aren't typing. Press i to type, or u to take back the last change.";
const UNDONE: &str = "Taken back. Ctrl+r brings it back.";
const NO_SEARCH: &str = "There is no search here. f and a letter goes to that letter in the line.";
const COMMANDS: &str = "Here, :wq sends, :q closes and :q! throws away.";
const SAVING: &str = "Saving...";
const KEPT: &str = "The draft is kept. :wq or Ctrl+s sends it.";
const NOTHING_NEW: &str = "There is nothing to keep yet.";

/// What is typed in the last line, behind a `:` for a command.
#[derive(Debug)]
pub(super) struct TypedLine {
    pub sign: char,
    pub text: Input,
}

/// `Alt` with a letter, which is an `Esc` and then this letter: many terminals send the same
/// for both, and Neovim takes them alike.
fn behind_esc(event: KeyEvent) -> Option<KeyEvent> {
    let others = event.modifiers.difference(KeyModifiers::SHIFT);
    let is_letter = matches!(event.code, KeyCode::Char(_));
    (is_letter && others == KeyModifiers::ALT).then(|| KeyEvent {
        modifiers: event.modifiers.difference(KeyModifiers::ALT),
        ..event
    })
}

impl PostSheet {
    /// Whether an `Esc` ends typing first. In a new comment that never had a word there is
    /// nothing to go through. The form for time has other fields, so there it closes at once.
    pub(super) fn can_navigate(&self) -> bool {
        let is_edit = matches!(self.page.kind, PostKind::Edit(_));
        !self.is_time() && (is_edit || !self.text.text().is_empty() || self.text.had_text())
    }

    /// Whether closing would leave a draft without a word where there were some.
    pub fn is_emptied(&self) -> bool {
        self.can_navigate() && self.text.text().trim().is_empty()
    }

    /// Whether `Ctrl+c` ends something here, as in Vim. It never closes the form.
    pub fn has_use_for_ctrl_c(&self) -> bool {
        let is_unfinished = self.command.is_some() || !self.text.unfinished().is_empty();
        let ends_typing = !self.text.is_navigating() && self.can_navigate();
        !self.is_time() && (is_unfinished || ends_typing)
    }

    /// The two keys in one, or `None` if this is another one.
    pub(super) fn on_quick_esc(&mut self, event: KeyEvent) -> Option<PostWish> {
        let letter = behind_esc(event).filter(|_| !self.is_time())?;
        if self.text.is_navigating() && self.command.is_none() {
            // An `Esc` too many must not close the form.
            self.text.forget_keys();
        } else {
            let wish = self.on_key(KeyEvent::from(KeyCode::Esc));
            if wish != PostWish::Nothing {
                return Some(wish);
            }
        }
        Some(self.on_key(letter))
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
            // Without the engine, this key begins it anew.
            VimWish::Undone => self.told = (!self.is_alone).then_some(UNDONE),
            VimWish::Line(sign) => {
                let text = Input::default();
                self.command = Some(TypedLine { sign, text });
            }
            VimWish::Send => return PostWish::Send,
            VimWish::Drop => return PostWish::Drop,
            VimWish::Close => return PostWish::Close,
        }
        wish
    }

    /// A key behind a `:`, `/` or `?`.
    pub(super) fn on_line_key(&mut self, event: KeyEvent) -> PostWish {
        let Some(TypedLine {
            sign,
            text: command,
        }) = &mut self.command
        else {
            return PostWish::Nothing;
        };
        match event.code {
            KeyCode::Enter => {
                let (is_command, typed) = (*sign == ':', std::mem::take(command));
                self.command = None;
                if !is_command {
                    self.told = Some(NO_SEARCH);
                    return PostWish::Nothing;
                }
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
