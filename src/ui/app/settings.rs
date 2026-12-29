//! Opens the settings file of the profile in the user's own editor.

use std::path::PathBuf;

use super::{App, Effect};
use crate::domain::FoundFile;

const NO_SETTINGS: &str = "The demo has no settings. :connect sets up your accounts.";
pub(super) const ONCE_SAVED: &str =
    "All changes count once you open cruisectl again, most within a minute.";

/// Where the settings are. The demo has none.
#[derive(Default)]
pub(super) struct OwnSettings {
    file: Option<PathBuf>,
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
    pub fn with_settings_file(self, file: Option<PathBuf>) -> Self {
        Self {
            settings: OwnSettings { file },
            ..self
        }
    }

    pub(super) fn open_settings(&mut self) -> Vec<Effect> {
        let file = self.settings.to_open();
        if file.is_none() {
            self.messages.inform(NO_SETTINGS);
        }
        file.map(Effect::View).into_iter().collect()
    }

    pub(super) fn is_settings_file(&self, file: &FoundFile) -> bool {
        self.settings.to_open().as_ref() == Some(file)
    }
}
