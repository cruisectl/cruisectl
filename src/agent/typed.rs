//! A key that the user types for the agents, for programs without a command that takes one.

use serde_json::Value;

use super::leak::{self, LoginValues, SHORTEST};

/// What our command writes.
pub(super) const FILE: &str = "key.json";

/// Which key it is.
pub(super) struct TypedKey {
    /// The variable in which its program gets it.
    pub name: &'static str,
    /// What the user is asked for.
    pub called: &'static str,
    /// How each of them starts.
    pub start: &'static str,
    /// What is typed instead of one gets this answer.
    pub wrong: &'static str,
}

impl TypedKey {
    /// The key, and what no result may hold. `None` for one with other letters, which its
    /// program could change, and for one that doesn't look like a key: it could not be found in
    /// a result later.
    pub fn find(&self, login: &[u8]) -> Option<(String, LoginValues)> {
        let login: Value = serde_json::from_slice(login).ok()?;
        let is_usual = |c: char| c.is_ascii_alphanumeric() || "_./-".contains(c);
        let key = login[self.name].as_str()?;
        let is_key = key.starts_with(self.start) && key.chars().all(is_usual);
        let values = leak::one(key).filter(|_| is_key)?;
        Some((key.into(), values))
    }

    /// What the user types isn't shown, and no argument has it. The letters are those of
    /// [`TypedKey::find`], so they can't end the text in the file.
    pub fn login_command(&self, folder: &str) -> String {
        let Self {
            name,
            called,
            start,
            wrong,
        } = self;
        format!(
            "cd '{folder}' && LC_ALL=C sh -c 'umask 077; trap \"stty echo; exit 1\" 2; \
             stty -echo; printf \"{called}: \"; read -r key; stty echo; echo; \
             case \"$key\" in *[!A-Za-z0-9_./-]*) key=;; {start}*) ;; *) key=;; esac; \
             [ \"${{#key}}\" -ge {SHORTEST} ] || {{ echo \"{wrong}\"; exit 1; }}; \
             printf \"{{\\\"{name}\\\": \\\"%s\\\"}}\" \"$key\" >new && mv new {FILE} && \
             echo \"Saved for the agents.\"'"
        )
    }
}
