//! GitHub Copilot CLI in a terminal, where it may not start yet.

use super::agents::Known;
use super::live::{Adapter, Ask, Command, LiveError};
use crate::ai::{AiError, Program, Version};

/// Its login lies where the commands of an agent can read it, and is one for GitHub, whose
/// API has to be open for it. No document says what it may do there. Until that is known, an
/// agent could perhaps push or publish with it.
pub(super) const KNOWN: Known = Known {
    terminal: &Terminal,
    agent: Err(LiveError::UnknownRights),
};

/// The oldest one whose options were looked at.
const FIRST: Version = Version(1, 0, 116);

/// Where it checks the login, and its service. **The first one is all of GitHub's
/// API**, since only whole hosts can be allowed: whoever has a token can write
/// there. So [`KNOWN`] doesn't let it start yet.
const HOSTS: [&str; 5] = ["api.github.com", MODELS[0], MODELS[1], MODELS[2], MODELS[3]];
/// The service with the models. Which one of the last three is used depends on
/// the plan of the user, which we don't know.
const MODELS: [&str; 4] = [
    "api.githubcopilot.com",
    "api.individual.githubcopilot.com",
    "api.business.githubcopilot.com",
    "api.enterprise.githubcopilot.com",
];

/// The servers that a repo names in its settings are not off: they start once the
/// user trusts the folder.
const ALWAYS: [&str; 4] = [
    "--no-auto-update",
    // Otherwise it would load conversations from other computers.
    "--sync-session=off",
    "--disable-builtin-mcps",
    // The option before leaves this one on.
    "--disable-mcp-server=computer-use",
];

pub(super) struct Terminal;

impl Adapter for Terminal {
    /// It reads its temp folder without a question, so the task needs no rule.
    fn command(&self, ask: Ask) -> Result<Command, LiveError> {
        let version = Version::find(ask.version);
        if version.is_none_or(|version| version < FIRST) {
            return Err(LiveError::Choice(AiError::WrongVersion {
                program: Program::Copilot,
                version: version.map(|version| version.to_string()),
                advice: "Update it and try again.",
            }));
        }
        let home = &ask.places.home;
        let mut arguments: Vec<String> = ALWAYS.map(String::from).into();
        // Has the login if there is no keyring. A command of the agent can still
        // read it.
        arguments.extend(
            ["read", "write"].map(|tool| format!("--deny-tool={tool}({home}/config.json)")),
        );
        arguments.extend(ask.model.map(|model| format!("--model={model}")));
        let id = ask.conversation.id;
        arguments.push(if ask.conversation.is_started {
            format!("--resume={id}")
        } else {
            format!("--session-id={id}")
        });
        arguments.extend(ask.words.map(|words| format!("--interactive={words}")));
        Ok(Command {
            arguments,
            environment: vec![
                ("COPILOT_HOME", home.into()),
                ("COPILOT_CACHE_HOME", format!("{home}/cache").into()),
                // The option leaves the updates of plugins on.
                ("COPILOT_AUTO_UPDATE", "false".into()),
            ],
            hosts: &HOSTS,
            model: None,
        })
    }
}
