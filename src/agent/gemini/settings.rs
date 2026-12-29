//! The files that Gemini CLI gets from us in its home.
//!
//! What makes it ask are the rules. A folder without trust keeps the settings, servers, hooks
//! and variables of the repo out. The settings switch off what no agent needs.

use std::fmt::Write;

use serde_json::{Value, json};

use crate::agent::Rights;

/// With the rules. Gemini CLI names it when it tells which rules count.
pub(super) const RULES: &str = "cruisectl.toml";
/// The settings of `rg`, with which Gemini CLI searches. It has no option of its own for this:
/// a file `.ignore` or `.rgignore` would hide others, and `rg` leaves out all whose name begins
/// with a dot, such as `.github`. The search would say that nothing is there.
pub(super) const SEARCH: &str = "ripgreprc";
pub(super) const HIDES_NOTHING: &str = "--no-ignore-dot\n--hidden\n";
/// So it says which of the rules are of the kind that nothing can overrule.
const HIGHEST: u32 = 5;

/// These only look at files in the work folder and at what a command has written that the
/// user has allowed. The last one keeps the list of what the agent wants to do, which is in no
/// file: who has to agree to harmless things all the time soon agrees to everything.
const HARMLESS: [&str; 7] = [
    "glob",
    "grep_search",
    "list_background_processes",
    "list_directory",
    "read_background_output",
    "read_file",
    "write_todos",
];
/// They would send something to other places, or start agents and texts of the repo. Google
/// does the search on the web, so our sandbox can't stop that one.
const OFF: [&str; 4] = [
    "activate_skill",
    "google_web_search",
    "invoke_agent",
    "web_fetch",
];

/// What a step may use. Each of them is there by its name, so that a new one isn't.
const STEP_READS: [&str; 4] = ["glob", "grep_search", "list_directory", "read_file"];
const STEP_RUNS: [&str; 3] = ["list_background_processes", "read_background_output", SHELL];
const STEP_EDITS: [&str; 2] = ["replace", "write_file"];
const SHELL: &str = "run_shell_command";
/// Fits whatever a tool gets.
const ANY: &str = ".";

/// What a home is for.
#[derive(Clone, Copy)]
pub(super) enum Mode {
    /// The user is asked.
    Terminal,
    /// Nobody is there, so what isn't allowed is forbidden. With the most turns.
    Step(Rights, u32),
}

/// The tools of a step.
pub(super) fn tools(rights: Rights) -> impl Iterator<Item = &'static str> {
    let (runs, edits): (&[&str], &[&str]) = match rights {
        Rights::Read => (&[], &[]),
        Rights::Try => (&STEP_RUNS, &[]),
        Rights::Write => (&STEP_RUNS, &STEP_EDITS),
    };
    let more = runs.iter().chain(edits).copied();
    STEP_READS.into_iter().chain(more)
}

#[derive(Clone)]
struct Rule {
    tool: &'static str,
    /// Only for calls that this fits, as a regular expression.
    fits: Option<&'static str>,
    decision: &'static str,
    /// Of 1,000. The highest one that fits counts.
    priority: u32,
    /// Whether it only counts if there is a user to ask, or only if there is none.
    with_user: Option<bool>,
}

fn all_rules(mode: Mode) -> Vec<Rule> {
    let of = |tool, decision, priority, with_user| Rule {
        tool,
        fits: None,
        decision,
        priority,
        with_user,
    };
    match mode {
        Mode::Terminal => {
            let mut rules = HARMLESS.map(|tool| of(tool, "allow", 990, None)).to_vec();
            rules.extend(OFF.map(|tool| of(tool, "deny", 990, None)));
            // Gemini CLI allows commands that it holds for harmless, such as `uniq`, which can
            // write to a file, although a rule says that it has to ask. It only keeps to a rule
            // for certain commands, so this one is for all of them.
            rules.push(Rule {
                fits: Some(ANY),
                ..of(SHELL, "ask_user", 985, Some(true))
            });
            rules.push(of("*", "ask_user", 980, Some(true)));
            rules.push(of("*", "deny", 970, Some(false)));
            rules
        }
        Mode::Step(rights, _) => {
            let rules = tools(rights).map(|tool| Rule {
                // The same the other way round: it would ask before those that it holds for
                // dangerous, such as `rm -f`, and nobody can answer.
                fits: (tool == SHELL).then_some(ANY),
                ..of(tool, "allow", 990, None)
            });
            rules.chain([of("*", "deny", 970, None)]).collect()
        }
    }
}

/// The file with our rules.
pub(super) fn rules(mode: Mode) -> String {
    let mut text = String::new();
    for rule in all_rules(mode) {
        let Rule {
            tool,
            decision,
            priority,
            ..
        } = rule;
        let _ = write!(
            text,
            "[[rule]]\ntoolName = \"{tool}\"\ndecision = \"{decision}\"\npriority = {priority}\n"
        );
        if let Some(fits) = rule.fits {
            let _ = writeln!(text, "argsPattern = \"{fits}\"");
        }
        if let Some(with_user) = rule.with_user {
            let _ = writeln!(text, "interactive = {with_user}");
        }
        if tool == SHELL && decision == "allow" {
            // Otherwise a command with `>` or `$(...)` would be forbidden, since nobody can be
            // asked.
            text.push_str("allowRedirection = true\nallowCommandSubstitution = true\n");
        }
        text.push('\n');
    }
    text
}

/// Whether ours are all the rules of the highest kind in this answer to `/policies list`.
pub(super) fn has_only_our_rules(answer: &str, mode: Mode) -> bool {
    let weight = |line: &str| {
        let (_, rest) = line.split_once("[Priority: ")?;
        rest.split_once(']')?.0.parse::<f64>().ok()
    };
    let is_highest = |line: &&str| {
        // What nobody can read could be anything.
        line.contains("[Priority: ") && weight(line).is_none_or(|one| one >= HIGHEST.into())
    };
    let without_number = |line: &str| Some(line.split_once(". ")?.1.trim_end().to_string());
    let found = answer.lines().filter(is_highest).map(without_number);
    let ours = all_rules(mode).into_iter().map(|rule| {
        let decision = rule.decision.to_uppercase();
        let fits = rule.fits.map(|fits| format!(" (args match: `{fits}`)"));
        let weight = f64::from(HIGHEST) + f64::from(rule.priority) / 1000.0;
        Some(format!(
            "**{decision}** tool: `{}`{} [Priority: {weight}] [Source: Admin: {RULES}]",
            rule.tool,
            fits.unwrap_or_default()
        ))
    });
    let (mut found, mut ours): (Vec<_>, Vec<_>) = (found.collect(), ours.collect());
    found.sort_unstable();
    ours.sort_unstable();
    found == ours
}

/// The real Gemini CLI 0.74.1 was started with these in a folder that has hooks, servers,
/// skills, rules and a key of its own. After a change here or in the versions, try it again.
pub(super) fn ours(mode: Mode) -> Value {
    let mut settings = json!({
        "advanced": {
            "autoConfigureMemory": false,
            // Otherwise the key in a file of the repo would count, and the code would go to
            // the account of somebody else.
            "ignoreLocalEnv": true,
        },
        "experimental": {"enableAgents": false},
        "general": {
            "checkpointing": {"enabled": false},
            "enableAutoUpdate": false,
            "enableAutoUpdateNotification": false,
            "plan": {"enabled": false},
            "sessionRetention": {"enabled": false},
            "topicUpdateNarration": false,
        },
        "hooksConfig": {"enabled": false},
        "ide": {"enabled": false},
        "privacy": {"usageStatisticsEnabled": false},
        "security": {
            "auth": {"enforcedType": "gemini-api-key", "selectedType": "gemini-api-key"},
            "disableAlwaysAllow": true,
            "disableYoloMode": true,
            // Without a user, Gemini CLI ends in a folder without trust. So for a step this is
            // off, and only `GEMINI_RESTRICTED_MODE` says that there is no trust.
            "folderTrust": {"enabled": matches!(mode, Mode::Terminal)},
        },
        "skills": {"enabled": false},
        "telemetry": {"enabled": false},
    });
    if let Mode::Step(rights, turns) = mode {
        // Zero would be no turn at all.
        settings["model"] = json!({"maxSessionTurns": turns.max(1)});
        // An agent could hide a file from the one that reviews its work.
        settings["context"] = json!({"fileFiltering": {
            "respectGeminiIgnore": false,
            "respectGitIgnore": rights != Rights::Read,
        }});
    }
    settings
}

/// The same for a question about Gemini CLI itself. Without a turn, it doesn't look for its
/// service, which would take a minute.
pub(super) fn for_question(mode: Mode) -> Value {
    let mut settings = ours(mode);
    settings["model"] = json!({"maxSessionTurns": 0});
    settings
}

/// Says that this folder has no trust, also if one above it had.
pub(super) fn trust(folder: &str) -> Value {
    json!({ folder: "DO_NOT_TRUST" })
}

#[cfg(test)]
mod tests {
    use toml::Table;

    use super::*;

    const MODES: [Mode; 4] = [
        Mode::Terminal,
        Mode::Step(Rights::Read, 7),
        Mode::Step(Rights::Try, 7),
        Mode::Step(Rights::Write, 7),
    ];

    /// The tools with this decision, and whether it only counts with a user.
    fn decided(mode: Mode, decision: &str) -> Vec<(String, Option<bool>)> {
        let rules: Table = rules(mode).parse().expect("TOML");
        let rules = rules["rule"].as_array().expect("rules").clone();
        let fit = rules
            .iter()
            .filter(|rule| rule["decision"].as_str() == Some(decision));
        let of = |rule: &toml::Value| {
            let with_user = rule.get("interactive").and_then(toml::Value::as_bool);
            (
                rule["toolName"].as_str().expect("a tool").to_string(),
                with_user,
            )
        };
        fit.map(of).collect()
    }

    /// Those that can change something ask the user, also new ones that nobody knows yet.
    #[test]
    fn all_but_reading_asks_the_user_or_is_forbidden() {
        let always = |tools: &[&str]| -> Vec<_> {
            tools.iter().map(|tool| (tool.to_string(), None)).collect()
        };
        assert_eq!(decided(Mode::Terminal, "allow"), always(&HARMLESS));
        let asks = decided(Mode::Terminal, "ask_user");
        assert_eq!(
            asks,
            [SHELL, "*"].map(|tool| (tool.to_string(), Some(true)))
        );
        let mut denied = always(&OFF);
        denied.push(("*".into(), Some(false)));
        assert_eq!(decided(Mode::Terminal, "deny"), denied);
    }

    #[test]
    fn a_step_has_only_the_tools_that_we_name() {
        let has = |rights| decided(Mode::Step(rights, 7), "allow");
        assert_eq!(
            has(Rights::Read),
            STEP_READS.map(|tool| (tool.to_string(), None))
        );
        assert_eq!(has(Rights::Write).len(), 9);
        let edits = |(tool, _): &(String, _)| ["replace", "write_file"].contains(&tool.as_str());
        let mut runs = has(Rights::Write);
        runs.retain(|rule| !edits(rule));
        assert_eq!(has(Rights::Try), runs);
        assert_eq!(runs.len(), 7);
        for rights in [Rights::Read, Rights::Try, Rights::Write] {
            let mode = Mode::Step(rights, 7);
            assert_eq!(decided(mode, "deny"), [("*".to_string(), None)]);
            assert_eq!(decided(mode, "ask_user"), []);
        }
    }

    /// The sandbox limits what a command can do, not its form.
    #[test]
    fn a_step_can_run_every_kind_of_command() {
        let rules: Table = rules(Mode::Step(Rights::Write, 7)).parse().expect("TOML");
        let rules = rules["rule"].as_array().expect("rules");
        let is_shell = |rule: &&toml::Value| rule["toolName"].as_str() == Some(SHELL);
        let shell = rules.iter().find(is_shell).expect("a rule");
        for form in ["allowRedirection", "allowCommandSubstitution"] {
            assert_eq!(shell[form].as_bool(), Some(true), "{form}");
        }
        // Seen with the real Gemini CLI 0.74.1: without it, `rm -f a` was forbidden.
        assert_eq!(shell["argsPattern"].as_str(), Some(ANY));
    }

    /// The first one that fits with the highest number counts.
    #[test]
    fn the_rule_for_all_tools_counts_last() {
        for mode in MODES {
            let named = all_rules(mode).into_iter().filter(|rule| rule.tool != "*");
            assert!(named.into_iter().all(|rule| rule.priority > 980));
            let others = all_rules(mode).into_iter().filter(|rule| rule.tool == "*");
            assert!(others.into_iter().all(|rule| rule.priority <= 980));
        }
    }

    /// Seen with the real Gemini CLI 0.74.1: without it, `uniq a b` wrote to `b` and nobody was
    /// asked.
    #[test]
    fn a_command_that_gemini_holds_for_harmless_asks_too() {
        let rules: Table = rules(Mode::Terminal).parse().expect("TOML");
        let rules = rules["rule"].as_array().expect("rules");
        let mut own = rules
            .iter()
            .filter(|rule| rule["toolName"].as_str() == Some(SHELL));
        let rule = own.next().expect("a rule for commands");
        assert!(own.next().is_none());
        assert_eq!(rule["argsPattern"].as_str(), Some(ANY));
        assert_eq!(rule["interactive"].as_bool(), Some(true));
        assert!(rule.get("allowRedirection").is_none());
        let of_all = rules
            .iter()
            .filter(|rule| rule["toolName"].as_str() == Some("*"));
        for other in of_all {
            assert!(other["priority"].as_integer() < rule["priority"].as_integer());
        }
    }

    /// What each of them keeps out was seen with the real Gemini CLI 0.74.1.
    #[test]
    fn nothing_of_the_repo_and_no_other_service_is_let_in() {
        for settings in MODES
            .iter()
            .flat_map(|mode| [ours(*mode), for_question(*mode)])
        {
            for (place, value) in [
                ("/advanced/ignoreLocalEnv", json!(true)),
                ("/general/enableAutoUpdate", json!(false)),
                ("/hooksConfig/enabled", json!(false)),
                ("/privacy/usageStatisticsEnabled", json!(false)),
                ("/security/auth/enforcedType", json!("gemini-api-key")),
                ("/security/disableAlwaysAllow", json!(true)),
                ("/security/disableYoloMode", json!(true)),
                ("/skills/enabled", json!(false)),
                ("/telemetry/enabled", json!(false)),
            ] {
                assert_eq!(settings.pointer(place), Some(&value), "{place}");
            }
        }
    }

    /// Gemini CLI ends if it asks for trust and nobody is there.
    #[test]
    fn only_a_terminal_asks_for_trust() {
        let asks = |mode| ours(mode)["security"]["folderTrust"]["enabled"].clone();
        assert_eq!(MODES.map(asks), [true, false, false, false]);
    }

    /// What Git leaves out can be a lot, such as what a build has made, and one with a
    /// shell can look at it with a command.
    #[test]
    fn no_file_can_be_hidden_from_a_reviewer() {
        let hides = |mode| {
            let filter = ours(mode)["context"]["fileFiltering"].clone();
            ["respectGeminiIgnore", "respectGitIgnore"].map(|name| filter[name].as_bool())
        };
        let [terminal, reads, tries, writes] = MODES.map(hides);
        assert_eq!(terminal, [None, None]);
        assert_eq!(reads, [Some(false), Some(false)]);
        assert_eq!(tries, [Some(false), Some(true)]);
        assert_eq!(writes, tries);
    }

    #[test]
    fn a_step_holds_its_limit_for_the_turns() {
        let turns = |mode| ours(mode).pointer("/model/maxSessionTurns").cloned();
        assert_eq!(turns(Mode::Terminal), None);
        assert_eq!(turns(Mode::Step(Rights::Write, 7)), Some(json!(7)));
        assert_eq!(turns(Mode::Step(Rights::Write, 0)), Some(json!(1)));
    }
}
