//! Reads the key out of the file that our login command writes, and writes one for an agent.

use serde_json::Value;

use crate::agent::leak::{self, LoginValues, SHORTEST};

const NAME: &str = "GEMINI_API_KEY";

/// The key, and what no result may hold. `None` for one that Gemini CLI would change, as it
/// leaves out all other letters, and for one that doesn't look like a key: it could not be
/// found in a result later.
pub(super) fn find(login: &[u8]) -> Option<(String, LoginValues)> {
    let login: Value = serde_json::from_slice(login).ok()?;
    let is_usual = |c: char| c.is_ascii_alphanumeric() || "_./-".contains(c);
    let key = login[NAME].as_str()?;
    let values = leak::one(key).filter(|_| key.chars().all(is_usual))?;
    Some((key.into(), values))
}

/// The file with variables that Gemini CLI reads in its home.
pub(super) fn file_with(key: &str) -> String {
    format!("{NAME}={key}\n")
}

/// Gemini CLI has no command that takes a key. What the user types isn't shown, and no argument
/// has it. The letters are those of [`find`], so they can't end the text in the file.
pub(super) fn login_command(folder: &str) -> String {
    format!(
        "cd '{folder}' && LC_ALL=C sh -c 'umask 077; trap \"stty echo; exit 1\" 2; stty -echo; \
         printf \"Gemini API key: \"; read -r key; stty echo; echo; \
         case \"$key\" in *[!A-Za-z0-9_./-]*) key=;; esac; \
         [ \"${{#key}}\" -ge {SHORTEST} ] || {{ echo \"This is no API key.\"; exit 1; }}; \
         printf \"{{\\\"{NAME}\\\": \\\"%s\\\"}}\" \"$key\" >new && mv new {FILE} && \
         echo \"Saved for the agents.\"'"
    )
}

/// What the command writes.
pub(super) const FILE: &str = "key.json";
