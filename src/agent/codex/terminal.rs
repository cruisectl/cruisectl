//! Codex in a terminal, with a key of the user. Its version is checked before it gets a
//! home, and what it asks before it starts.

use super::HOSTS;
use crate::agent::live::{Adapter, AsUser, Ask, Command, LiveError, Unguarded};
use crate::domain::split_level;

pub(super) struct Terminal;

impl Adapter for Terminal {
    fn command(&self, ask: Ask) -> Result<Command, LiveError> {
        let mut arguments = vec![
            // Otherwise a server stays in the background after the end.
            "--no-daemon".into(),
            // A setting that this version doesn't know is an error, and not left out.
            "--strict-config".into(),
        ];
        // How hard it thinks is in its settings, since it has no option for that here.
        let model = ask.model.map(|model| split_level(model).0);
        arguments.extend(model.map(|model| format!("--model={model}")));
        // Codex doesn't read them itself in a folder without trust.
        let rules = "Before you change anything, read the rules of the repo in `AGENTS.md`, if it \
                     has that file.";
        arguments.extend(ask.words.map(|words| format!("{words} {rules}")));
        Ok(Command {
            arguments,
            environment: vec![("CODEX_HOME", ask.places.home.into())],
            hosts: &HOSTS,
            model: None,
        })
    }

    fn unguarded(&self) -> Option<Unguarded> {
        Some(as_user)
    }
}

/// What it asks is up to the settings of the user, as in their own terminal.
fn as_user(ask: &AsUser) -> Vec<String> {
    let (model, level) = ask.model.map(split_level).unzip();
    let mut arguments: Vec<String> = Vec::new();
    arguments.extend(model.map(|model| format!("--model={model}")));
    let level = level.flatten();
    // A name in the settings, whose value is read as TOML.
    arguments.extend(level.map(|level| format!("--config=model_reasoning_effort=\"{level}\"")));
    arguments.push(ask.words.into());
    arguments
}
