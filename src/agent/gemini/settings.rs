//! The files that Gemini CLI gets from us in its home.
//!
//! What makes it ask are the rules. A folder without trust keeps the settings, servers, hooks
//! and variables of the repo out. The settings switch off what no agent needs.

use std::fmt::Write;

use serde_json::{Value, json};

/// With the rules. Gemini CLI names it when it tells which rules count.
pub(super) const RULES: &str = "cruisectl.toml";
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

const SHELL: &str = "run_shell_command";
/// Fits whatever a tool gets.
const ANY: &str = ".";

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

fn all_rules() -> impl Iterator<Item = Rule> {
    let of = |tools: &'static [&str], decision, priority, with_user| {
        tools.iter().map(move |tool| Rule {
            tool,
            fits: None,
            decision,
            priority,
            with_user,
        })
    };
    // Gemini CLI allows commands that it holds for harmless, such as `uniq`, which can write
    // to a file, although a rule says that it has to ask. It only keeps to a rule for certain
    // commands, so this one is for all of them.
    let commands = Rule {
        tool: SHELL,
        fits: Some(ANY),
        decision: "ask_user",
        priority: 985,
        with_user: Some(true),
    };
    of(&HARMLESS, "allow", 990, None)
        .chain(of(&OFF, "deny", 990, None))
        .chain([commands])
        .chain(of(&["*"], "ask_user", 980, Some(true)))
        .chain(of(&["*"], "deny", 970, Some(false)))
}

/// The file with our rules.
pub(super) fn rules() -> String {
    let mut text = String::new();
    for rule in all_rules() {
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
        text.push('\n');
    }
    text
}

/// Whether ours are all the rules of the highest kind in this answer to `/policies list`.
pub(super) fn has_only_our_rules(answer: &str) -> bool {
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
    let ours = all_rules().map(|rule| {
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
pub(super) fn ours() -> Value {
    json!({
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
            "folderTrust": {"enabled": true},
        },
        "skills": {"enabled": false},
        "telemetry": {"enabled": false},
    })
}

/// The same for a question about Gemini CLI itself. Without a turn, it doesn't look for its
/// service, which would take a minute.
pub(super) fn for_question() -> Value {
    let mut settings = ours();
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

    /// Those that can change something ask the user, also new ones that nobody knows yet.
    #[test]
    fn all_but_reading_asks_the_user_or_is_forbidden() {
        let rules: Table = rules().parse().expect("TOML");
        let rules = rules["rule"].as_array().expect("rules");
        let of = |decision: &str| -> Vec<_> {
            let fit = rules
                .iter()
                .filter(|rule| rule["decision"].as_str() == Some(decision));
            fit.map(|rule| {
                (
                    rule["toolName"].as_str().expect("a tool"),
                    &rule["priority"],
                )
            })
            .collect()
        };
        assert_eq!(
            of("allow")
                .iter()
                .map(|(tool, _)| *tool)
                .collect::<Vec<_>>(),
            HARMLESS
        );
        assert_eq!(of("ask_user"), [(SHELL, &985.into()), ("*", &980.into())]);
        let denied = of("deny");
        // Without a user, nothing that isn't allowed by its name happens.
        assert_eq!(denied.last(), Some(&("*", &970.into())));
        assert_eq!(
            denied[..OFF.len()]
                .iter()
                .map(|(tool, _)| *tool)
                .collect::<Vec<_>>(),
            OFF
        );
        for rule in rules
            .iter()
            .filter(|rule| rule["toolName"].as_str() == Some("*"))
        {
            let with_user = rule["interactive"].as_bool().expect("it says for whom");
            assert_eq!(with_user, rule["decision"].as_str() == Some("ask_user"));
        }
    }

    /// Seen with the real Gemini CLI 0.74.1: without it, `uniq a b` wrote to `b` and nobody was
    /// asked.
    #[test]
    fn a_command_that_gemini_holds_for_harmless_asks_too() {
        let rules: Table = rules().parse().expect("TOML");
        let rules = rules["rule"].as_array().expect("rules");
        let mut own = rules
            .iter()
            .filter(|rule| rule["toolName"].as_str() == Some(SHELL));
        let rule = own.next().expect("a rule for commands");
        assert!(own.next().is_none());
        assert_eq!(rule["argsPattern"].as_str(), Some(ANY));
        assert_eq!(rule["interactive"].as_bool(), Some(true));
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
        for settings in [ours(), for_question()] {
            for (place, value) in [
                ("/advanced/ignoreLocalEnv", json!(true)),
                ("/general/enableAutoUpdate", json!(false)),
                ("/hooksConfig/enabled", json!(false)),
                ("/privacy/usageStatisticsEnabled", json!(false)),
                ("/security/auth/enforcedType", json!("gemini-api-key")),
                ("/security/disableAlwaysAllow", json!(true)),
                ("/security/disableYoloMode", json!(true)),
                ("/security/folderTrust/enabled", json!(true)),
                ("/skills/enabled", json!(false)),
                ("/telemetry/enabled", json!(false)),
            ] {
                assert_eq!(settings.pointer(place), Some(&value), "{place}");
            }
        }
    }
}
