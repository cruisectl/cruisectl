//! What an organization may say about Codex so that it still writes stories.
//!
//! Its files count more than our options, or say something where we say nothing. They could
//! give the model the internet, a server, or the files of the user. So all that isn't known
//! to be harmless stops it, as with an agent.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::codex::switched_off;
use super::{AiError, Program};
use crate::agent::codex::company::{COMPANY, is_harmless, only_forbids_to_read};
use crate::agent::company::{Company, Found, Stop, look};

/// How macOS names the profile for Codex.
const PROFILE: &str = "com.openai.codex.plist";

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

/// Such a profile can say all that the files can, in a form that we don't read. So it stops
/// Codex, whatever it says.
pub(super) fn check_profiles(place: &Path) -> Result<(), AiError> {
    let program = Program::Codex;
    let unread = |file: &Path| AiError::Settings {
        program,
        file: file.into(),
    };
    let of_users = match folders(place) {
        Ok(folders) => folders,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(unread(place)),
    };
    for folder in [place.to_path_buf()].into_iter().chain(of_users) {
        let file = folder.join(PROFILE);
        match file.symlink_metadata() {
            Ok(_) => {
                return Err(AiError::Organization {
                    program,
                    setting: None,
                    file,
                });
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err(unread(&file)),
        }
    }
    Ok(())
}

fn folders(place: &Path) -> io::Result<Vec<PathBuf>> {
    let mut folders = Vec::new();
    for entry in fs::read_dir(place)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            folders.push(entry.path());
        }
    }
    folders.sort_unstable();
    Ok(folders)
}

fn stop(key: &str, value: &Value) -> Option<Stop> {
    let is_fine = match key {
        // The user reads that its hooks run, and that we can't show which login and which
        // service it takes. Where Codex would ask, nobody is there, and then it refuses.
        "allow_managed_hooks_only"
        | "allowed_approval_policies"
        | "allowed_login_methods"
        | "approval_policy"
        | "chatgpt_base_url"
        | "cli_auth_credentials_store"
        | "forced_chatgpt_workspace_id"
        | "forced_login_method"
        | "hooks"
        | "model"
        | "model_provider"
        | "model_providers"
        | "model_reasoning_effort"
        | "openai_base_url" => true,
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
