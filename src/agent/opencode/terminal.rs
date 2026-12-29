//! `OpenCode` 2 in a terminal, with a key of the user for one service or with a model on
//! this computer. Its version is
//! checked before it gets a home.

use std::path::Path;

use serde_json::{Value, json};

use super::{KEY, NO_OTHERS, Service, Source, environment, session_of};
use crate::agent::live::{Adapter, Ask, Command, LiveError, Names};
use crate::ai::Program;
use crate::pty::SHORT_TEMP;

pub(super) struct Terminal;

impl Adapter for Terminal {
    fn command(&self, ask: Ask) -> Result<Command, LiveError> {
        let model = ask.model.ok_or(LiveError::NoModel(Program::OpenCode))?;
        let source = match Service::of(model).map_err(LiveError::Model)? {
            Service::Online(service) => Source::Online(service),
            Service::Local(_) => Source::Local(ask.local.cloned().ok_or(LiveError::UnknownPlace)?),
        };
        let mut arguments = vec![
            // Otherwise a server that already runs is used, with its settings. The model
            // has no option here, only a setting.
            "--standalone".into(),
            // Goes on with it, or begins it under this ID.
            format!("--session={}", session_of(ask.conversation)),
        ];
        arguments.extend(ask.words.map(|words| format!("--prompt={words}")));
        let settings = settings(model, &source, &ask.places);
        let mut environment = environment(Path::new(&ask.places.home), &settings);
        let (name, value) = NO_OTHERS;
        environment.push((name, value.into()));
        // The user could switch the questions off in the window, and by accident.
        let window = json!({ "session": { "permissions": "prompt" } });
        environment.push(("OPENCODE_CLI_CONFIG_CONTENT", window.to_string().into()));
        Ok(Command {
            arguments,
            environment,
            hosts: source.hosts(),
            model: source.model(),
        })
    }
}

/// A rule with a mistake is left out without a word, and then `OpenCode` asks for
/// nothing. So it is asked before each start whether it has them all.
fn settings(model: &str, source: &Source, places: &Names) -> Value {
    let Names { folder, home, temp } = places;
    let rule = |action, resource: &str, effect| json!({ "action": action, "resource": resource, "effect": effect });
    // A command of the agent can still read it.
    let key = format!("{home}/{KEY}");
    let settings = json!({
        "share": "disabled",
        "update": "disable",
        // They run commands without a question, later or after each change.
        "automations": false,
        "formatter": false,
        "lsp": false,
        // The rules of the repo, which are left out with its settings. If there are none,
        // that is no error.
        "instructions": [format!("{folder}/AGENTS.md")],
        "policies": [
            rule("provider.use", "*", "deny"),
            rule("provider.use", source.only_name(), "allow"),
            rule("mcp.use", "*", "deny"),
            rule("plugin.use", "*", "deny"),
            rule("skill.use", "*", "deny"),
            rule("websearch.use", "*", "deny"),
        ],
        // The last one that fits counts. So all that isn't named here is asked for, also
        // what a later version adds.
        "permissions": [
            rule("*", "*", "ask"),
            rule("read", "*", "allow"),
            rule("read", "*.env", "ask"),
            rule("read", "*.env.*", "ask"),
            rule("glob", "*", "allow"),
            rule("grep", "*", "allow"),
            rule("question", "*", "allow"),
            rule("external_directory", &format!("{temp}/*"), "allow"),
            rule("external_directory", &format!("{SHORT_TEMP}/*"), "allow"),
            // The whole of what a tool gave, if it was too long for the model.
            rule("external_directory", &format!("{home}/data/opencode/tool-output/*"), "allow"),
            // A program that the agent writes. Some of what it can do asks for nothing, such
            // as a new worktree with the commands of the repo for it.
            rule("execute", "*", "deny"),
            rule("read", &key, "deny"),
            rule("edit", &key, "deny"),
        ],
        // OpenCode refuses these two agents any change, but the rules above come after its
        // own ones. A plain "deny" still counts after the user said "always" to another
        // agent. The one for `general` doesn't.
        "agents": {
            "explore": { "permissions": [
                rule("edit", "*", "deny"),
                rule("subagent", "*", "deny"),
            ]},
            "plan": { "permissions": [
                rule("edit", "*", "deny"),
                rule("subagent", "general", "deny"),
            ]},
            // It asks the model for a title before the work begins. A model on this computer
            // often answers one question at a time, and then the agent waits for minutes.
            "title": { "disabled": true },
        },
    });
    source.add_only(settings, model, Path::new(home))
}
