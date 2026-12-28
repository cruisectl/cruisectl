//! Claude Code in a terminal.

use crate::agent::home::LOGIN;
use crate::agent::live::{Adapter, Ask, Command, LiveError, TASK, limit};
use crate::ai::Version;

/// Where it finds its service, and where it renews its login.
const HOSTS: [&str; 2] = ["api.anthropic.com", "platform.claude.com"];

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
        // In one argument, so that no name can become an option.
        arguments.extend(ask.model.map(|model| format!("--model={model}")));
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
            add(
                "--allowedTools",
                format!("Read(/{}/{TASK})", ask.places.temp),
            );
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
}
