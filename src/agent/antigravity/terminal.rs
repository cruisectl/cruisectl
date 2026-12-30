//! Antigravity CLI in a terminal, with a key of the user. Its version is checked before it gets
//! a home, and what it asks before it starts.

use super::settings::AGENT;
use crate::agent::live::{Adapter, Ask, Command, LiveError};
use crate::ai::model_options;

/// All that it can reach.
pub(super) const HOSTS: [&str; 1] = ["generativelanguage.googleapis.com"];

pub(super) struct Terminal;

impl Adapter for Terminal {
    /// Its variables come with its home.
    fn command(&self, ask: Ask) -> Result<Command, LiveError> {
        let mut arguments = vec![format!("--agent={AGENT}")];
        arguments.extend(model_options(ask.model, "--effort"));
        arguments.extend(
            ask.words
                .map(|words| format!("--prompt-interactive={words}")),
        );
        Ok(Command {
            arguments,
            environment: Vec::new(),
            hosts: &HOSTS,
            model: None,
        })
    }
}
