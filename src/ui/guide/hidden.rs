//! A field for what nobody may see, not even for a moment.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use zeroize::Zeroizing;

use crate::clean::clean;
use crate::secrets::Secret;
use crate::ui::screens::prompt::input::typed_character;

/// More than most tokens have, so that it seldom has to grow.
const ROOM: usize = 1024;

/// Shows only how much was typed. It has no `Debug`, and its memory is wiped.
pub(super) struct HiddenField(Zeroizing<String>);

impl HiddenField {
    pub fn new() -> Self {
        Self(Zeroizing::new(String::with_capacity(ROOM)))
    }

    /// How many characters there are.
    pub fn count(&self) -> usize {
        self.0.chars().count()
    }

    /// `None` if nothing was typed.
    pub fn secret(&self) -> Option<Secret> {
        let typed = self.0.trim();
        (!typed.is_empty()).then(|| Secret::new(typed))
    }

    /// The cursor always stays at the end: nobody could see where it is.
    pub fn on_key(&mut self, key: KeyEvent) {
        let is_ctrl = key.modifiers == KeyModifiers::CONTROL;
        match key.code {
            KeyCode::Backspace => drop(self.0.pop()),
            KeyCode::Char('u' | 'w') if is_ctrl => self.0.clear(),
            KeyCode::Char(c) => {
                if let Some(c) = typed_character(c, key.modifiers) {
                    self.insert(c.encode_utf8(&mut [0; 4]));
                }
            }
            _ => {}
        }
    }

    /// Only the first line, as whoever copies a token often copies the line end too.
    pub fn on_paste(&mut self, text: &str) {
        let line = text.lines().find(|line| !line.trim().is_empty());
        self.insert(&Zeroizing::new(clean(line.unwrap_or_default())));
    }

    fn insert(&mut self, text: &str) {
        if self.0.len() + text.len() > self.0.capacity() {
            // A text that grows by itself would leave a copy behind.
            let room = (self.0.len() + text.len()) * 2;
            let mut larger = Zeroizing::new(String::with_capacity(room));
            larger.push_str(&self.0);
            self.0 = larger;
        }
        self.0.push_str(text);
    }
}
