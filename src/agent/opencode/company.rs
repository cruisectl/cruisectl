//! What a company may say about `OpenCode` without allowing an agent more than we do, and
//! which services it forbids.

use serde_json::{Map, Value, json};

use super::Service;
use crate::agent::Runner;
use crate::agent::company::{Company, Stop};
use crate::agent::refusal::Refusal;
use crate::ai::Program;

pub(in crate::agent) const COMPANY: Company = Company {
    folder: "opencode",
    on_macos: None,
    files: &["opencode.json", "opencode.jsonc"],
    more_files: None,
    harmless_files: &[],
    unfit_files: &[],
    placeholders: &["{env:", "{file:"],
    stop: |key, value| (!is_harmless(key, value)).then(|| Stop::More(key.into())),
};
/// What our rules forbid the agent, at least in part. A question about it would be more.
pub(in crate::agent) const FORBIDDEN: [&str; 3] = ["execute", "read", "edit"];

impl Runner {
    /// In a terminal, the service has another name in our settings, see
    /// [`only`](super::only). So `OpenCode` wouldn't notice that a company forbids it.
    pub(super) async fn company_allows(&self, service: &Service) -> Result<(), Refusal> {
        let name = service.name();
        let settings = self.settings_of_company(Program::OpenCode).await;
        let settings = settings.map_err(Refusal::Company)?;
        if settings.iter().any(|settings| forbids(settings, name)) {
            return Err(Refusal::Company(format!(
                "Your company's settings for OpenCode on this computer don't allow {name}. Choose \
                 another model or AI program, or ask whoever manages this computer."
            )));
        }
        Ok(())
    }
}

/// All rules in there forbid something, see [`is_harmless`].
fn forbids(settings: &Map<String, Value>, service: &str) -> bool {
    let list = |key: &str| settings.get(key).and_then(Value::as_array);
    let mut disabled = list("disabled_providers").into_iter().flatten();
    let mut policies = list("policies").into_iter().flatten();
    // What can't be read counts for all.
    let fits =
        |pattern: &Value, name: &str| pattern.as_str().is_none_or(|text| is_like(text, name));
    disabled.any(|name| fits(name, service))
        || policies.any(|rule| {
            let mut actions = ["provider.use", "integration.use"].into_iter();
            actions.any(|action| fits(&rule["action"], action)) && fits(&rule["resource"], service)
        })
}

/// `OpenCode` has `*` for any text in its rules, and `?` for one letter. A space and `*` at
/// the end can also be missing.
fn is_like(pattern: &str, name: &str) -> bool {
    let start = pattern.strip_suffix(" *");
    fits_whole(pattern, name) || start.is_some_and(|start| fits_whole(start, name))
}

fn fits_whole(pattern: &str, name: &str) -> bool {
    let Some(first) = pattern.chars().next() else {
        return name.is_empty();
    };
    let rest = &pattern[first.len_utf8()..];
    if first == '*' {
        let rest = rest.trim_start_matches('*');
        let mut ends = name.char_indices().map(|(at, _)| &name[at..]);
        return fits_whole(rest, "") || ends.any(|end| fits_whole(rest, end));
    }
    let mut letters = name.chars();
    letters
        .next()
        .is_some_and(|letter| first == '?' || first == letter)
        && fits_whole(rest, letters.as_str())
}

/// Whether this rule allows no more than ours, if it counts after them.
pub(super) fn is_stricter(rule: &Value) -> bool {
    let action = rule["action"].as_str().unwrap_or("*");
    let is_plain = !action.contains(['*', '?']) && !FORBIDDEN.contains(&action);
    rule["effect"] == "deny" || rule["effect"] == "ask" && is_plain
}

fn is_harmless(key: &str, value: &Value) -> bool {
    let all = |fits: fn(&Value) -> bool| value.as_array().is_some_and(|all| all.iter().all(fits));
    match key {
        "$schema" | "disabled_providers" => true,
        "permissions" => all(is_stricter),
        "policies" => all(|rule| rule["effect"] == "deny"),
        // The same as in our settings, or as without any.
        "share" => value == "disabled",
        "update" => value == "disable",
        "automations" | "formatter" | "lsp" | "snapshots" | "warming"
        // These and the next two have the names of version 1, and still count.
        | "autoshare" | "autoupdate" | "snapshot" => value == false,
        "permission" => is_stricter_in_version_1(value),
        "tools" => value
            .as_object()
            .is_some_and(|tools| tools.values().all(|is_on| is_on == false)),
        _ => false,
    }
}

/// There, the rules are one effect for everything, or one or more for each tool.
fn is_stricter_in_version_1(rules: &Value) -> bool {
    let fits = |action: &str, effect: &Value| {
        // All of them are the right to edit now.
        let is_edit = ["write", "patch", "apply_patch"].contains(&action);
        let action = if is_edit { "edit" } else { action };
        is_stricter(&json!({ "action": action, "effect": effect }))
    };
    match rules {
        Value::Object(rules) => rules.iter().all(|(action, effect)| match effect {
            Value::Object(effects) => effects.values().all(|effect| fits(action, effect)),
            effect => fits(action, effect),
        }),
        effect => fits("*", effect),
    }
}
