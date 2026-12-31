//! Claude Code in a terminal.

use super::command::HOSTS;
use crate::agent::home::LOGIN;
use crate::agent::live::{Adapter, AsUser, Ask, Command, LiveError, Unguarded, limit, task_place};
use crate::ai::{Version, model_options};

/// The first one that can go on by itself after a usage limit.
const FIRST_THAT_CONTINUES: Version = Version(2, 1, 234);

/// The rules and settings of the repo stay, and Claude Code asks whether to
/// trust them.
const ALWAYS: [&str; 4] = [
    "--strict-mcp-config",
    "--no-chrome",
    "--setting-sources=user,project",
    // Otherwise the settings of the repo could choose one that asks less.
    "--permission-mode=default",
];

pub(super) struct Terminal;

impl Adapter for Terminal {
    fn command(&self, ask: Ask) -> Result<Command, LiveError> {
        let mut arguments: Vec<String> = ALWAYS.map(String::from).into();
        arguments.extend(model_options(ask.model, "--effort"));
        let mut add = |option: &str, value: String| arguments.extend([option.into(), value]);
        let version = Version::find(ask.version);
        let can_continue = version.is_some_and(|version| version >= FIRST_THAT_CONTINUES);
        let continues = ask.continues_after_limit && can_continue;
        add("--settings", limit::settings(continues));
        // Keeps the login out of the conversation. A command of the agent can
        // still read it.
        let login = format!("Read(//**/{LOGIN}),Edit(//**/{LOGIN})");
        add("--disallowedTools", login);
        if ask.words.is_some() {
            // It lies outside of the work folder, so there would be a question.
            // In a rule, a second slash begins a full path.
            add("--allowedTools", format!("Read(/{})", task_place()));
        }
        // The options for tools take any number of values, so the first words may
        // not follow them.
        let option = if ask.conversation.is_started {
            "--resume"
        } else {
            "--session-id"
        };
        add(option, ask.conversation.id.to_string());
        arguments.extend(ask.words);
        Ok(Command {
            arguments,
            environment: vec![
                ("CLAUDE_CONFIG_DIR", ask.places.home.into()),
                ("DISABLE_AUTOUPDATER", "1".into()),
                // For reports, and also so that no session is published as a page
                // on claude.ai. That would go to the host that has to be open.
                ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".into()),
                ("CLAUDE_CODE_DISABLE_ARTIFACT", "1".into()),
                ("ENABLE_CLAUDEAI_MCP_SERVERS", "false".into()),
            ],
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
    // As in the sandbox: a second slash begins a full path, and the words come last.
    arguments.extend(["--allowedTools".into(), format!("Read(/{})", ask.task)]);
    arguments.extend(["--session-id".into(), ask.conversation.to_string()]);
    arguments.push(ask.words.into());
    arguments
}
