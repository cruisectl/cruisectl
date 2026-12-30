//! The files that Antigravity CLI gets from us.
//!
//! The rules say what it may do without a question. The description of the agent names its tools
//! and its work folder, and keeps rules, skills and hooks of others out.

use serde_json::{Value, json};

use crate::agent::Rights;

/// What our agent is called, also in the name of its file.
pub(super) const AGENT: &str = "cruisectl";

const READS: [&str; 2] = ["read_file", SHELL];
const EDITS: [&str; 2] = ["edit_file", "write_file"];
/// It has no other tool to list or search files, so also a step that only reads needs it. The
/// sandbox keeps that one from changing anything.
const SHELL: &str = "run_command";
/// Antigravity CLI adds this one itself. It only looks after commands that still run.
const ADDED: &str = "manage_task";

/// These would send something to other places. Our description of the agent has none of the
/// tools for that, so this only matters if a later version forgets it.
const NEVER: [&str; 3] = ["read_url(*)", "execute_url(*)", "mcp(*)"];

/// What a home is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    /// The user is asked.
    Terminal,
    /// Nobody is there to ask. Without a rule that allows it, Antigravity CLI would leave out
    /// what the agent wants to do, and end as if all were done.
    Step(Rights),
}

/// The tools that we name.
fn named(mode: Mode) -> impl Iterator<Item = &'static str> {
    let edits: &[&str] = match mode {
        Mode::Step(Rights::Read | Rights::Try) => &[],
        Mode::Step(Rights::Write) | Mode::Terminal => &EDITS,
    };
    READS.iter().chain(edits).copied()
}

/// All that a step may use.
pub(super) fn tools(rights: Rights) -> impl Iterator<Item = &'static str> {
    named(Mode::Step(rights)).chain([ADDED])
}

/// The rules for a work folder, whose name can't end one.
pub(super) fn permissions(mode: Mode, folder: &str, temp: &str) -> Value {
    match mode {
        Mode::Terminal => json!({
            "allow": [format!("read_file({folder})"), format!("read_file({temp})")],
            "ask": ["command(*)", "write_file(*)"],
            "deny": NEVER,
        }),
        Mode::Step(_) => json!({
            "allow": ["command(*)", "read_file(*)", "write_file(*)"],
            "deny": NEVER,
        }),
    }
}

/// What makes it ask in a terminal, besides the rules.
pub(super) const ASKS: [(&str, &str); 3] = [
    ("agentMode", ""),
    ("modelProvider", "gemini"),
    ("toolPermission", "request-review"),
];

/// The real Antigravity CLI 1.6.6 was started with these beside a repo that has hooks, servers,
/// skills, plugins and rules. After a change here or in the versions, try it again. `empty` is
/// the folder in which it starts.
pub(super) fn ours(permissions: &Value, empty: &str) -> Value {
    let mut settings = json!({
        "permissions": permissions,
        // Otherwise it asks about this folder first.
        "trustedWorkspaces": [empty],
    });
    for (name, value) in ASKS {
        settings[name] = value.into();
    }
    settings
}

/// In the place of what a company sets. It counts more than all other settings.
pub(super) fn admin() -> Value {
    json!({
        "mcpControls": {"mcpEnabled": false},
        "pluginControls": {"pluginsDisabled": true},
    })
}

/// Antigravity CLI makes this file for itself, and doesn't start if it can't.
pub(super) fn project() -> Value {
    json!({"id": "default-cli-project", "name": "CLI Project", "projectResources": {}})
}

/// Says that the user has seen the first questions, such as the one about colours.
pub(super) fn seen() -> Value {
    json!({
        "consumerOnboardingComplete": true,
        "enterpriseOnboardingComplete": false,
        "onboardingComplete": true,
    })
}

/// Describes our agent, with what it has to know about its folder.
pub(super) fn agent(mode: Mode, folder: &str) -> String {
    let tools: Vec<_> = named(mode).collect();
    let tools = tools.join(", ");
    let more = match mode {
        Mode::Terminal => {
            "Before you change anything, read the rules of the repo in `GEMINI.md` and \
             `AGENTS.md`, if it has those files."
        }
        // Its own instructions tell it to put long answers into such a file.
        Mode::Step(_) => {
            "Nobody sees your artifacts, so write none. Your last message has to say all that you \
             were asked for."
        }
    };
    format!(
        "---\nname: {AGENT}\ndescription: Works on a story\ntools: [{tools}]\n\
         inheritCustomizations: false\nsubagent: false\nmainAgent: true\n---\n\n\
         Your work folder is `{folder}`. That is what a task calls the current folder or the \
         working directory, and all files of the project are in there. Your commands start there. \
         For every other tool, write the full path. The empty folder that is named as your \
         workspace has nothing to do with your work.\n\n{more}\n"
    )
}

/// `bash` reads this before each command of the agent, since Antigravity CLI itself runs in
/// another folder and with another home. The key stays with it, though a command that looks for
/// it can still find it.
pub(super) fn before_commands(home: &str, folder: &str, empty: &str) -> String {
    let [home, folder, empty] = [home, folder, empty].map(quoted);
    format!(
        "if [ -n \"$ANTIGRAVITY_AGENT\" ]; then\n    unset BASH_ENV GEMINI_API_KEY\n    \
         export HOME={home}\n    [ \"$PWD\" != {empty} ] || cd {folder} || exit\nfi\n"
    )
}

/// As one word for a shell.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEPS: [Mode; 3] = [
        Mode::Step(Rights::Read),
        Mode::Step(Rights::Try),
        Mode::Step(Rights::Write),
    ];

    fn rules(mode: Mode) -> Value {
        permissions(mode, "/work", "/tmp/own")
    }

    #[test]
    fn in_a_terminal_only_reading_the_work_needs_no_question() {
        let rules = rules(Mode::Terminal);
        assert_eq!(
            rules["allow"],
            json!(["read_file(/work)", "read_file(/tmp/own)"])
        );
        assert_eq!(rules["ask"], json!(["command(*)", "write_file(*)"]));
    }

    /// Antigravity CLI would end without a word at the first question.
    #[test]
    fn a_step_is_never_asked() {
        for mode in STEPS {
            let rules = rules(mode);
            assert_eq!(
                rules["allow"],
                json!(["command(*)", "read_file(*)", "write_file(*)"])
            );
            assert_eq!(rules.get("ask"), None);
        }
    }

    #[test]
    fn a_step_has_only_the_tools_that_we_name() {
        let has = |mode| agent(mode, "/work").lines().nth(3).map(String::from);
        let reads = Some("tools: [read_file, run_command]".into());
        let all = Some("tools: [read_file, run_command, edit_file, write_file]".into());
        assert_eq!(STEPS.map(has), [reads.clone(), reads, all.clone()]);
        assert_eq!(has(Mode::Terminal), all);
    }

    /// What each of them keeps out was seen with the real Antigravity CLI 1.6.6.
    #[test]
    fn nothing_of_the_repo_and_no_other_service_is_let_in() {
        for mode in [STEPS[0], STEPS[1], STEPS[2], Mode::Terminal] {
            assert!(agent(mode, "/work").contains("\ninheritCustomizations: false\n"));
            let settings = ours(&rules(mode), "/empty");
            assert_eq!(settings["permissions"]["deny"], json!(NEVER));
            assert_eq!(settings["trustedWorkspaces"], json!(["/empty"]));
            assert_eq!(settings["modelProvider"], "gemini");
            assert_eq!(settings["toolPermission"], "request-review");
        }
        assert_eq!(admin()["mcpControls"]["mcpEnabled"], false);
        assert_eq!(admin()["pluginControls"]["pluginsDisabled"], true);
    }

    #[test]
    fn a_name_can_not_end_a_word_for_the_shell() {
        assert_eq!(quoted("/it's $HOME"), r"'/it'\''s $HOME'");
    }
}
