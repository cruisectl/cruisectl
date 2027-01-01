//! Opens the settings file of the profile in the user's own editor.

use std::path::PathBuf;

use super::{App, Effect};
use crate::domain::FoundFile;

const NO_SETTINGS: &str = "The demo has no settings. :connect sets up your accounts.";
const ONCE_SAVED: &str = "All changes count once you open cruisectl again, most within a minute.";

/// Says what is wrong with the settings file as it is now.
pub type SettingsCheck = Box<dyn Fn() -> Result<(), String>>;

/// Where the settings are. The demo has none.
#[derive(Default)]
pub(super) struct OwnSettings {
    file: Option<PathBuf>,
    check: Option<SettingsCheck>,
}

impl OwnSettings {
    fn to_open(&self) -> Option<FoundFile> {
        let file = self.file.as_ref()?;
        Some(FoundFile {
            path: file.display().to_string(),
            line: 1,
            copy: None,
        })
    }
}

impl App {
    /// Without a file, there are no settings to change.
    #[must_use]
    pub fn with_settings_file(self, file: Option<PathBuf>, check: SettingsCheck) -> Self {
        let settings = OwnSettings {
            file,
            check: Some(check),
        };
        Self { settings, ..self }
    }

    pub(super) fn open_settings(&mut self) -> Vec<Effect> {
        let file = self.settings.to_open();
        if file.is_none() {
            self.front.messages.inform(NO_SETTINGS);
        }
        file.map(Effect::View).into_iter().collect()
    }

    /// After the editor. With a mistake in it, the next window wouldn't open.
    pub(super) fn say_how_settings_are(&mut self, file: &FoundFile) {
        if self.settings.to_open().as_ref() != Some(file) {
            return;
        }
        match self.settings.check.as_ref().map(|check| check()) {
            Some(Err(why)) => {
                let text =
                    format!("{why} Open :settings again to repair this, or cruisectl won't start.");
                self.front.messages.fail(&text);
            }
            _ => self.front.messages.inform(ONCE_SAVED),
        }
    }
}
