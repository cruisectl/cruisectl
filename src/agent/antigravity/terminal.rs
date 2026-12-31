//! Antigravity CLI in a terminal, with a key of the user. Its version is checked before it gets
//! a home, and what it asks before it starts.

use super::settings::AGENT;
use crate::agent::live::{Adapter, AsUser, Ask, Command, LiveError, Unguarded};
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

    fn unguarded(&self) -> Option<Unguarded> {
        Some(as_user)
    }
}

/// What it asks is up to the settings of the user, as in their own terminal.
fn as_user(ask: &AsUser) -> Vec<String> {
    let mut arguments: Vec<String> = model_options(ask.model, "--effort").collect();
    arguments.push(format!("--prompt-interactive={}", ask.words));
    arguments
}
