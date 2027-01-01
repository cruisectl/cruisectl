//! What a company may say about Codex without allowing an agent more than we do.
//!
//! In a terminal, Codex asks before each command and each change of a file only because we
//! mark the folder as untrusted. Its policy is then `untrusted`. Where a company allows only
//! others, Codex takes one of those and says nothing, and with some it never asks.
//!
//! The first two files count more than our settings, the last one less. But what we don't
//! set counts from there too, so all three are read in the same way.

use serde_json::{Map, Value};

use crate::agent::company::{Company, Stop};

pub(crate) const COMPANY: Company = Company {
    folder: "codex",
    on_macos: Some(crate::agent::company::OnMacos {
        folder: "codex",
        profile: "com.openai.codex.plist",
    }),
    files: &["requirements.toml", "managed_config.toml", "config.toml"],
    more_files: None,
    harmless_files: &[],
    unfit_files: &[],
    placeholders: &[],
    stop,
};

/// Parts that no agent needs. Others can be safeguards, such as the question before an agent
/// types into a program that already runs.
pub(crate) const PARTS: [&str; 12] = [
    "apps",
    "browser_use",
    "browser_use_external",
    "computer_use",
    "goals",
    "hooks",
    "image_generation",
    "in_app_browser",
    "memories",
    "multi_agent",
    "plugins",
    "remote_plugin",
];

fn stop(key: &str, value: &Value) -> Option<Stop> {
    let more = |name: &str| Some(Stop::More(name.into()));
    let unfit = |name: &str| Some(Stop::Unfit(name.into()));
    let has = |wanted: &str| {
        let list = value.as_array();
        list.is_some_and(|list| list.iter().any(|one| one == wanted))
    };
    match key {
        "allowed_approval_policies" if !has("untrusted") => more(key),
        // An agent that works by itself has nobody who could answer.
        "allowed_approval_policies" if !has("never") => unfit(key),
        // Its own sandbox can't start inside ours. Without `read-only` in the list, Codex
        // doesn't start at all.
        "allowed_sandbox_modes" if !has("danger-full-access") || !has("read-only") => unfit(key),
        "sandbox_mode" if value != "danger-full-access" => unfit(key),
        "permissions" if only_forbids_to_read(value) => unfit("permissions.filesystem.deny_read"),
        // Agents have a key in a file.
        "allowed_login_methods" if !has("api") => unfit(key),
        "forced_login_method" if value != "api" => unfit(key),
        "cli_auth_credentials_store" if value != "file" => unfit(key),
        "allowed_approval_policies"
        | "allowed_sandbox_modes"
        | "sandbox_mode"
        | "allowed_login_methods"
        | "forced_login_method"
        | "cli_auth_credentials_store" => None,
        "features" => stop_of_parts(value),
        _ if is_harmless(key, value) => None,
        _ => more(key),
    }
}

/// It only holds if Codex uses its own sandbox.
pub(crate) fn only_forbids_to_read(permissions: &Value) -> bool {
    has_only(permissions, "filesystem", |files| {
        has_only(files, "deny_read", |_| true)
    })
}

fn stop_of_parts(parts: &Value) -> Option<Stop> {
    let Value::Object(parts) = parts else {
        return Some(Stop::More("features".into()));
    };
    let is_needed = |(name, is_on): &(&String, &Value)| {
        !PARTS.contains(&name.as_str()) || **is_on != Value::Bool(false)
    };
    let (name, _) = parts.iter().find(is_needed)?;
    Some(Stop::More(format!("features.{name}")))
}

/// Whether it can't allow or start anything, whatever Codex is used for.
pub(crate) fn is_harmless(key: &str, value: &Value) -> bool {
    match key {
        // Only words, and which kinds of web search are left. We use none.
        "additional_developer_instructions" | "allowed_web_search_modes" => true,
        "allow_managed_hooks_only" => value == true,
        "allow_appshots"
        | "allow_browser_and_computer_use"
        | "allow_remote_control"
        | "check_for_update_on_startup" => value == false,
        // Otherwise an AI could answer in place of the user.
        "allowed_approvals_reviewers" => value
            .as_array()
            .is_some_and(|all| !all.is_empty() && all.iter().all(|one| one == "user")),
        "approvals_reviewer" => value == "user",
        "web_search" => value == "disabled",
        "analytics" | "feedback" => has_only(value, "enabled", |is_on| is_on == false),
        "history" => has_only(value, "persistence", |what| what == "none"),
        "mcp_servers" => value.as_object().is_some_and(Map::is_empty),
        "rules" => has_only(value, "prefix_rules", |rules| {
            rules
                .as_array()
                .is_some_and(|rules| rules.iter().all(is_stricter))
        }),
        _ => false,
    }
}

/// Of several rules for one command, Codex takes the strictest.
fn is_stricter(rule: &Value) -> bool {
    ["prompt", "prompt-user", "forbidden"]
        .iter()
        .any(|decision| rule["decision"] == *decision)
}

fn has_only(value: &Value, key: &str, fits: impl Fn(&Value) -> bool) -> bool {
    let table = value.as_object().filter(|table| table.len() == 1);
    table.and_then(|table| table.get(key)).is_some_and(fits)
}
