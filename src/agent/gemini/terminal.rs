//! Gemini CLI in a terminal, with a key of the user. Its version is checked before it gets a
//! home, and what it asks before it starts.

use std::ffi::OsString;
use std::path::Path;

use super::settings::RULES;
use crate::agent::live::{Adapter, Ask, Command, LiveError};

/// All that it can reach.
pub(super) const HOSTS: [&str; 1] = ["generativelanguage.googleapis.com"];

pub(super) struct Terminal;

impl Adapter for Terminal {
    fn command(&self, ask: Ask) -> Result<Command, LiveError> {
        let mut arguments = vec![
            option_for_rules(&ask.places.home),
            // It only reads files in there and in the work folder, and the task is there.
            format!("--include-directories={}", ask.places.temp),
        ];
        arguments.extend(ask.model.map(|model| format!("--model={model}")));
        // Gemini CLI doesn't read them itself in a folder without trust.
        let rules = "Before you change anything, read the rules of the repo in `GEMINI.md` and \
                     `AGENTS.md`, if it has those files.";
        let words = ask.words.map(|words| format!("{words} {rules}"));
        arguments.extend(words.map(|words| format!("--prompt-interactive={words}")));
        Ok(Command {
            arguments,
            environment: environment(&ask.places.home),
            hosts: &HOSTS,
            model: None,
        })
    }
}

/// `folder` is the one with its settings. The rules in there count more than all others.
pub(super) fn option_for_rules(folder: &str) -> String {
    format!("--admin-policy={folder}/{RULES}")
}

/// Its home is around the folder with its settings.
pub(super) fn environment(folder: &str) -> Vec<(&'static str, OsString)> {
    let home = Path::new(folder).parent().unwrap_or(Path::new("/"));
    vec![
        ("GEMINI_CLI_HOME", home.into()),
        // Otherwise it starts itself a second time.
        ("GEMINI_CLI_NO_RELAUNCH", "true".into()),
    ]
}
