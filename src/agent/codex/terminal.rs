//! Codex in a terminal, with a key of the user. Its version is checked before it gets a
//! home, and what it asks before it starts.

use super::HOSTS;
use crate::agent::live::{Adapter, Ask, Command, LiveError};

pub(super) struct Terminal;

impl Adapter for Terminal {
    fn command(&self, ask: Ask) -> Result<Command, LiveError> {
        let mut arguments = vec![
            // Otherwise a server stays in the background after the end.
            "--no-daemon".into(),
            // A setting that this version doesn't know is an error, and not left out.
            "--strict-config".into(),
        ];
        arguments.extend(ask.model.map(|model| format!("--model={model}")));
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
}
