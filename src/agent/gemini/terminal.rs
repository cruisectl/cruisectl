//! Gemini CLI in a terminal, with a key of the user. Its version is checked before it gets a
//! home, and what it asks before it starts.

use std::ffi::OsString;
use std::path::Path;

use super::settings::{Mode, RULES, SEARCH};
use crate::agent::Rights;
use crate::agent::live::{Adapter, Ask, Command, LiveError};
use crate::pty::SHORT_TEMP;

/// All that it can reach.
pub(super) const HOSTS: [&str; 1] = ["generativelanguage.googleapis.com"];

pub(super) struct Terminal;

impl Adapter for Terminal {
    fn command(&self, ask: Ask) -> Result<Command, LiveError> {
        let mut arguments = vec![
            option_for_rules(&ask.places.home),
            // It only reads files in there and in the work folder, and the task is there.
            format!("--include-directories={}", ask.places.temp),
            format!("--include-directories={SHORT_TEMP}"),
        ];
        arguments.extend(ask.model.map(|model| format!("--model={model}")));
        // Gemini CLI doesn't read them itself in a folder without trust.
        let rules = "Before you change anything, read the rules of the repo in `GEMINI.md` and \
                     `AGENTS.md`, if it has those files.";
        let words = ask.words.map(|words| format!("{words} {rules}"));
        arguments.extend(words.map(|words| format!("--prompt-interactive={words}")));
        Ok(Command {
            arguments,
            environment: environment(&ask.places.home, Mode::Terminal),
            hosts: &HOSTS,
            model: None,
        })
    }
}

/// `folder` is the one with its settings. The rules in there count more than all others.
pub(super) fn option_for_rules(folder: &str) -> String {
    format!("--admin-policy={folder}/{RULES}")
}

/// Its home is around the folder with its settings. A question needs the same as what comes
/// after it, or the repo could start programs there.
pub(super) fn environment(folder: &str, mode: Mode) -> Vec<(&'static str, OsString)> {
    let home = Path::new(folder).parent().unwrap_or(Path::new("/"));
    let mut all = vec![
        ("GEMINI_CLI_HOME", home.into()),
        // Otherwise it starts itself a second time.
        ("GEMINI_CLI_NO_RELAUNCH", "true".into()),
    ];
    if let Mode::Step(rights, _) = mode {
        // Nothing in the work folder may give orders, such as settings with programs to start,
        // or a `GEMINI.md` that an agent has left for the one that reviews its work.
        all.push(("GEMINI_RESTRICTED_MODE", "true".into()));
        // One that builds has no use for more.
        if rights != Rights::Write {
            all.push(("RIPGREP_CONFIG_PATH", format!("{folder}/{SEARCH}").into()));
        }
    }
    all
}
