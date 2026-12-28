//! What a company may say about Gemini CLI.
//!
//! It takes these files only from the administrator of the computer. In our sandbox nobody
//! can see whose they are, so it leaves them out there and only shows a warning. So nothing
//! in them can allow an agent more, but what they forbid doesn't count either. An agent only
//! starts if all of it is as in our own settings.

use serde_json::{Value, json};

use super::settings::{Mode, ours};
use crate::agent::company::{Company, Stop};

/// A file with rules in the folder `policies` is none of these, so it stops an agent. With
/// one, Gemini CLI would leave out ours.
pub(super) const COMPANY: Company = Company {
    folder: "gemini-cli",
    files: &["settings.json", "system-defaults.json"],
    more_files: None,
    harmless_files: &[],
    unfit_files: &[],
    placeholders: &[],
    stop,
};

/// These forbid something, and we don't do that for every agent.
const FORBIDS: [&str; 3] = ["security.auth.", "tools.core", "tools.exclude"];
/// Which servers are left. We use none.
const SERVERS: [&str; 2] = ["mcp.allowed", "mcp.excluded"];

fn stop(key: &str, value: &Value) -> Option<Stop> {
    let same = [ours(Mode::Terminal), also_harmless()];
    let same: Vec<_> = same.iter().map(|all| all.get(key)).collect();
    let name = first_other(key, value, &same)?;
    Some(if FORBIDS.iter().any(|start| name.starts_with(start)) {
        Stop::Unfit(name)
    } else {
        Stop::More(name)
    })
}

/// What only a company can set, and what we do in another way.
fn also_harmless() -> Value {
    json!({"admin": {
        "secureModeEnabled": true,
        "extensions": {"enabled": false},
        "mcp": {"enabled": false},
        "skills": {"enabled": false},
    }})
}

/// The whole name of the first setting that is none of the `same`.
fn first_other(name: &str, value: &Value, same: &[Option<&Value>]) -> Option<String> {
    if let Value::Object(group) = value {
        return group.iter().find_map(|(key, value)| {
            let same: Vec<_> = same
                .iter()
                .map(|one| one.and_then(|one| one.get(key)))
                .collect();
            first_other(&format!("{name}.{key}"), value, &same)
        });
    }
    let is_known = same.contains(&Some(value)) || SERVERS.contains(&name);
    (!is_known).then(|| name.into())
}
