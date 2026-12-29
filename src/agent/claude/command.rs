//! How Claude Code is started for a step.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::agent::home::LOGIN;
use crate::agent::program::Call;
use crate::agent::task::task;
use crate::agent::{Rights, StepJob};
use crate::ai;

/// Nobody can answer a question. Whatever the user, a folder or a repo adds is
/// left out, but the login stays.
const ALWAYS: [&str; 14] = [
    "-p",
    "--output-format",
    "stream-json",
    "--verbose",
    "--safe-mode",
    "--strict-mcp-config",
    // Leaves out the settings of the repo, which could name another service.
    "--setting-sources",
    "user",
    "--permission-mode",
    "dontAsk",
    "--permission-prompts",
    "none",
    "--no-chrome",
    "--disable-slash-commands",
];

/// Plugins that are part of Claude Code and that no step needs. The first one
/// tells the agent what the repo has in AGENTS.md. Safe mode keeps that out too,
/// but only as long as it stays so. The others are left alone: some guard the rules
/// of a company, and those we tried added nothing to what the agent reads.
pub(super) const SWITCHED_OFF: [&str; 3] = [
    "cc-plugin-agents-md",
    "cc-plugin-plugin-authoring",
    "cc-plugin-telemetry",
];

/// Where Claude Code finds its service, and where it renews its login.
const HOSTS: [&str; 2] = ["api.anthropic.com", "platform.claude.com"];

/// The tools that exist in a step. All of them may be used without a question.
pub(super) fn tools(rights: Rights) -> &'static [&'static str] {
    match rights {
        Rights::Read => &["Read", "Glob", "Grep"],
        Rights::Try => &["Bash", "Read", "Glob", "Grep"],
        Rights::Write => &["Bash", "Read", "Edit", "Write", "Glob", "Grep"],
    }
}

/// `home` is the folder with the login and the conversations, named as the program sees
/// it.
pub(in crate::agent) fn command(job: &StepJob, home: &Path) -> Call {
    let tools = tools(job.rights).join(",");
    let mut arguments: Vec<String> = ALWAYS.map(String::from).into();
    let mut add = |option: &str, value: String| arguments.extend([option.into(), value]);
    add("--tools", tools.clone());
    add("--allowedTools", tools);
    add("--disallowedTools", denied(home));
    add("--settings", settings().to_string());
    // Zero could mean that there is no limit.
    add("--max-turns", job.limits.turns.max(1).to_string());
    if let Some(dollars) = job.limits.dollars {
        add("--max-budget-usd", dollars.to_string());
    }
    let conversation = job.conversation;
    let option = if conversation.is_started {
        "--resume"
    } else {
        "--session-id"
    };
    add(option, conversation.id.to_string());
    if let Some(shape) = &job.shape {
        add("--json-schema", shape.to_string());
    }
    // In one argument, so that no name can become an option.
    let model = job.choice.model.as_ref();
    arguments.extend(model.map(|model| format!("--model={model}")));
    Call {
        program: ai::Program::Claude.command(),
        arguments,
        environment: vec![
            ("CLAUDE_CONFIG_DIR", home.into()),
            ("DISABLE_AUTOUPDATER", "1".into()),
            // Otherwise they can hold back the end for a long time.
            ("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1".into()),
            // Gives a result also if it can't start, so that we know why.
            ("CLAUDE_CODE_STARTUP_FAILURE_RESULTS", "1".into()),
            // It could not reach the places for these anyway.
            ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1".into()),
        ],
        input: task(job, None),
        hosts: &HOSTS,
        model: None,
    }
}

/// What counts besides the settings of the user. A name that a version doesn't know
/// changes nothing.
fn settings() -> Value {
    let off = SWITCHED_OFF.map(|plugin| (built_in(plugin), Value::Bool(false)));
    json!({"enabledPlugins": Map::from_iter(off)})
}

/// The full name of a plugin that is part of Claude Code. No marketplace can call
/// itself like this.
pub(super) fn built_in(plugin: &str) -> String {
    format!("{plugin}@builtin")
}

/// Keeps the tools away from the login, so that it can't get into a result. The
/// rules for `Read` also count for `Glob` and `Grep`, and those for `Edit` for
/// `Write`. A command of the agent can still read it.
fn denied(home: &Path) -> String {
    // The rule is a pattern in brackets, and a second slash begins a full path.
    let special = |c: char| r"\[]*?!()".contains(c);
    let mut folder = String::new();
    for c in home.display().to_string().chars() {
        folder.extend(special(c).then_some('\\'));
        folder.push(c);
    }
    // Also if a strange name of a folder is read in another way.
    let login = format!("//**/{LOGIN}");
    format!("Read(/{folder}/**),Read({login}),Edit(/{folder}/**),Edit({login})")
}
