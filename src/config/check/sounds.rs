//! The checks for the sounds of the notifications.

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::Checker;
use crate::config::{Sound, Sounds, expand_home};

const MESSAGE: &str = "\"sounds\" must be true or false, or a table like [notifications.sounds].";

impl Checker<'_> {
    /// They are in the table of the notifications.
    pub(super) fn sounds(&mut self, document: &DeTable<'_>) -> Sounds {
        let notifications = document.get("notifications");
        let Some(DeValue::Table(notifications)) = notifications.map(Spanned::get_ref) else {
            return Sounds::default();
        };
        let Some(value) = notifications.get("sounds") else {
            return Sounds::default();
        };
        let table = match value.get_ref() {
            DeValue::Boolean(true) => return Sounds::ours(),
            DeValue::Boolean(false) => return Sounds::default(),
            DeValue::Table(table) => table,
            _ => {
                self.report(value.span().start, MESSAGE);
                return Sounds::default();
            }
        };
        self.unknown_fields(table, &["needs_me", "finished", "failed"]);
        Sounds {
            needs_me: self.sound(table, "needs_me"),
            finished: self.sound(table, "finished"),
            failed: self.sound(table, "failed"),
        }
    }

    /// Whoever writes the table wants sounds, so what is left out is ours.
    fn sound(&mut self, table: &DeTable<'_>, key: &str) -> Sound {
        let Some(value) = table.get(key) else {
            return Sound::Ours;
        };
        let written = match value.get_ref() {
            DeValue::Boolean(true) => return Sound::Ours,
            DeValue::Boolean(false) => return Sound::Off,
            other => other.as_str().unwrap_or_default(),
        };
        let path = expand_home(written, self.home);
        // The engine can run in any folder.
        if !path.is_absolute() {
            let message = format!(
                "\"{key}\" must be a sound file, like ~/sounds/{key}.oga, or false for no sound."
            );
            self.report(value.span().start, message);
            return Sound::Ours;
        }
        if !path.is_file() {
            let warning =
                format!("The sound \"{written}\" is missing, so you hear the usual one instead.");
            self.warnings.push(warning);
        }
        Sound::File(path)
    }
}
