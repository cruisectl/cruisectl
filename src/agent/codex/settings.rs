//! The settings that Codex gets from us, as the file `config.toml` in its home.
//!
//! What makes it ask is the folder without trust: its policy is then `untrusted`, which no
//! setting can name. In a folder with trust, the repo could switch the questions off, start
//! servers and set more, so it has none for an agent that works by itself either.

use std::fmt::Write;

use toml::Value;

/// Parts that no agent needs, or that would ask somebody else than the user, start programs
/// or talk to other servers. `daemon_updates` stays on whatever the settings say, but it only
/// updates the server in the background, which no agent starts.
pub(super) const OFF: [&str; 20] = [
    "api_key_model_discovery",
    "apps",
    "browser_use",
    "browser_use_external",
    "browser_use_full_cdp_access",
    "computer_use",
    "daemon_auto_start",
    "external_agent_memory_import",
    "goals",
    "guardian_approval",
    "hooks",
    "image_generation",
    "in_app_browser",
    "memories",
    "plugin_sharing",
    "plugins",
    "remote_plugin",
    "skill_mcp_dependency_install",
    "statsig_gates",
    "tool_suggest",
];
/// Without a connection, it would try again for ever, and a step would only end with its time.
/// In a terminal, the user sees it and can stop.
pub(super) const ENDLESS: &str = "unbounded_connection_retries";
/// Every agent has this one. Where it is missing, the answer isn't the list that we know, and
/// says nothing about the others.
pub(super) const ALWAYS: &str = "shell_tool";

/// Codex would offer the newer one before the first question, and Enter would take it. It
/// asks once for each pair, so this says that it has. For a model that isn't here, the user
/// still sees the offer.
const NEWER: [(&str, &str); 4] = [
    ("gpt-5.5", "gpt-6-sol"),
    ("gpt-5.6-luna", "gpt-6-luna"),
    ("gpt-5.6-sol", "gpt-6-sol"),
    ("gpt-5.6-terra", "gpt-6-sol"),
];

/// Its own sandbox is off, since it can't start inside ours.
///
/// With some models, Codex would take the faster and more expensive service by itself.
const SAME: &str = r#"approvals_reviewer = "user"
check_for_update_on_startup = false
cli_auth_credentials_store = "file"
forced_login_method = "api"
sandbox_mode = "danger-full-access"
service_tier = "default"
web_search = "disabled"

[analytics]
enabled = false

[feedback]
enabled = false

[history]
persistence = "none"

[otel]
exporter = "none"
metrics_exporter = "none"
trace_exporter = "none"

# Otherwise the model gets the names and places of those in the repo.
[skills]
include_instructions = false

[skills.bundled]
enabled = false
"#;

/// Who allows what the agent does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Questions {
    /// The user, in the terminal.
    User,
    /// Nobody is there, so the sandbox is the only limit.
    Never,
}

/// For an agent in this folder, which thinks as hard as `level` says.
pub(super) fn settings(folder: &str, questions: Questions, level: Option<&str>) -> String {
    let mut text = String::new();
    if let Some(level) = level {
        let level = Value::String(level.into());
        let _ = writeln!(text, "model_reasoning_effort = {level}");
    }
    if questions == Questions::Never {
        // Without it, everything would be refused in a folder without trust.
        text += "approval_policy = \"never\"\n";
    }
    text += SAME;
    if questions == Questions::Never {
        // What helpers do and use up could not be counted.
        text += "\n[agents]\nenabled = false\n";
    }
    text += "\n[features]\n";
    for part in OFF {
        let _ = writeln!(text, "{part} = false");
    }
    if questions == Questions::Never {
        let _ = writeln!(text, "{ENDLESS} = false");
    }
    text += "\n[notice.model_migrations]\n";
    for (old, new) in NEWER {
        let _ = writeln!(text, "\"{old}\" = \"{new}\"");
    }
    let folder = Value::String(folder.into());
    let _ = write!(text, "\n[projects.{folder}]\ntrust_level = \"untrusted\"\n");
    text
}

#[cfg(test)]
mod tests {
    use toml::Table;

    use super::*;

    /// The real Codex 0.180.0 was asked whether it knows all of these names, with
    /// `--strict-config`. After a change here, ask it again.
    #[test]
    fn a_folder_with_any_name_has_no_trust() {
        for folder in ["/w", "/a folder/it's", "/say \"x\"", "/a.b/ä]", "/a\\b"] {
            let settings = settings(folder, Questions::User, None);
            let settings: Table = settings.parse().expect(folder);
            let trust = &settings["projects"][folder]["trust_level"];
            assert_eq!(trust.as_str(), Some("untrusted"), "{folder}");
            assert_eq!(settings["approvals_reviewer"].as_str(), Some("user"));
            assert_eq!(settings["features"]["hooks"].as_bool(), Some(false));
        }
    }

    #[test]
    fn the_model_hears_nothing_of_the_skills_in_the_repo() {
        let settings: Table = settings("/w", Questions::Never, None)
            .parse()
            .expect("settings");
        let skills = &settings["skills"];
        assert_eq!(skills["include_instructions"].as_bool(), Some(false));
        assert_eq!(skills["bundled"]["enabled"].as_bool(), Some(false));
    }

    #[test]
    fn nobody_pays_for_a_faster_answer_without_asking_for_it() {
        let settings: Table = settings("/w", Questions::Never, None)
            .parse()
            .expect("settings");
        assert_eq!(settings["service_tier"].as_str(), Some("default"));
    }
}
