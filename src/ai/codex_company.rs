//! What an organization may say about Codex so that it still writes stories.
//!
//! Its files count more than our options, or say something where we say nothing. They could
//! give the model the internet, a server, or the files of the user. So all that isn't known
//! to be harmless stops it, as with an agent.

use std::path::Path;

use serde_json::Value;

use super::codex::switched_off;
use super::{AiError, Program};
use crate::agent::codex::company::{COMPANY, is_harmless, only_forbids_to_read};
use crate::agent::company::{Company, Found, Stop, look};

const STORIES: Company = Company { stop, ..COMPANY };

/// `place` is the folder with those of all programs.
pub(super) fn check_company(place: &Path) -> Result<(), AiError> {
    let program = Program::Codex;
    Err(match look(&STORIES, &place.join(STORIES.folder)) {
        None => return Ok(()),
        Some(Found::More(setting, file) | Found::Unfit(setting, file)) => AiError::Organization {
            program,
            setting,
            file,
        },
        Some(Found::Unread(file)) => AiError::Settings { program, file },
    })
}

fn stop(key: &str, value: &Value) -> Option<Stop> {
    let is_fine = match key {
        // The user reads that these run.
        "hooks" | "allow_managed_hooks_only" => true,
        // Which login and which service it takes. The user reads that we can't show those.
        "allowed_login_methods"
        | "chatgpt_base_url"
        | "cli_auth_credentials_store"
        | "forced_chatgpt_workspace_id"
        | "forced_login_method"
        | "model"
        | "model_provider"
        | "model_providers"
        | "model_reasoning_effort"
        | "openai_base_url" => true,
        // Nobody is there who could answer, and then Codex refuses.
        "allowed_approval_policies" | "approval_policy" => true,
        // Our permissions still hold with these.
        "allowed_sandbox_modes" => {
            let modes = value.as_array();
            modes.is_some_and(|modes| modes.iter().any(|mode| mode == "read-only"))
        }
        "sandbox_mode" => value == "read-only",
        "permissions" => only_forbids_to_read(value),
        "features" => return stop_of_features(value),
        _ => is_harmless(key, value),
    };
    (!is_fine).then(|| Stop::More(key.into()))
}

/// Codex itself says whether one of those that we switch off is on.
fn stop_of_features(features: &Value) -> Option<Stop> {
    let Value::Object(features) = features else {
        return Some(Stop::More("features".into()));
    };
    let mut names = features.keys();
    let name = names.find(|name| !switched_off().any(|known| known == name.as_str()))?;
    Some(Stop::More(format!("features.{name}")))
}
