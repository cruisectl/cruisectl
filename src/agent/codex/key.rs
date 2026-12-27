//! Reads the key out of the file that `codex login` writes, and writes one for a step.

use serde_json::{Value, json};

/// `None` for a login with an account: that is renewed while an agent works, and nobody
/// could say whose the new one is.
pub(super) fn find(login: &[u8]) -> Option<String> {
    let login: Value = serde_json::from_slice(login).ok()?;
    let is_key = login["auth_mode"] == "apikey";
    let key = login["OPENAI_API_KEY"].as_str().filter(|_| is_key)?;
    Some(key.into())
}

/// Whether all of it was written.
pub(super) fn is_complete(login: &[u8]) -> bool {
    serde_json::from_slice::<Value>(login).is_ok_and(|login| login.is_object())
}

/// The same file with nothing but the key, since it can have an account beside it.
pub(super) fn file_with(key: &str) -> String {
    json!({"auth_mode": "apikey", "OPENAI_API_KEY": key}).to_string()
}
