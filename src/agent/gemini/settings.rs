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
/// user has allowed.
const READS: [&str; 6] = [
    "glob",
    "grep_search",
    "list_background_processes",
    "list_directory",
    "read_background_output",
    "read_file",
];
/// They would send something to other places, or start agents and texts of the repo. Google
/// does the search on the web, so our sandbox can't stop that one.
const OFF: [&str; 4] = [
    "activate_skill",
    "google_web_search",
    "invoke_agent",
    "web_fetch",
];

struct Rule {
    tool: &'static str,
    decision: &'static str,
    /// Of 100. The highest one that fits counts.
    weight: u32,
    /// Whether it only counts if there is a user to ask, or only if there is none.
    with_user: Option<bool>,
}

fn all_rules() -> impl Iterator<Item = Rule> {
    let of = |tools: &'static [&str], decision, weight, with_user| {
        tools.iter().map(move |tool| Rule {
            tool,
            decision,
            weight,
            with_user,
        })
    };
    of(&READS, "allow", 99, None)
        .chain(of(&OFF, "deny", 99, None))
        .chain(of(&["*"], "ask_user", 98, Some(true)))
        .chain(of(&["*"], "deny", 97, Some(false)))
}

/// The file with our rules.
pub(super) fn rules() -> String {
    let mut text = String::new();
    for rule in all_rules() {
        let Rule { tool, decision, .. } = rule;
        let priority = rule.weight * 10;
        let _ = write!(
            text,
            "[[rule]]\ntoolName = \"{tool}\"\ndecision = \"{decision}\"\npriority = {priority}\n"
        );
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
        let Rule { tool, weight, .. } = rule;
        Some(format!(
            "**{decision}** tool: `{tool}` [Priority: {HIGHEST}.{weight}] [Source: Admin: {RULES}]"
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
            READS
        );
        assert_eq!(of("ask_user"), [("*", &980.into())]);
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
