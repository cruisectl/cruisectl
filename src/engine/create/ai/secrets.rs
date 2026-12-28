//! Secrets in a text that has to go to a program as it is, since what the AI makes of it
//! gets into a story. The user decides about each such text.

use sha2::{Digest, Sha256};

use crate::domain::AiTarget;
use crate::domain::pr_text::shows_secret;

/// The texts of a request that seem to show one.
#[derive(Debug, Default)]
pub(super) struct ShownSecrets {
    /// Where they are, such as `your note`.
    places: Vec<String>,
    hashes: Vec<String>,
}

impl ShownSecrets {
    pub fn in_texts<'a>(texts: impl IntoIterator<Item = (String, &'a str)>) -> Self {
        let mut found = Self::default();
        for (place, text) in texts {
            if shows_secret(text) {
                found.places.push(place);
                found.hashes.push(hash(text));
            }
        }
        found
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    pub fn hashes(&self) -> Vec<String> {
        self.hashes.clone()
    }

    /// Whether the user has said yes to all of them.
    pub fn are_in(&self, agreed: &AiTarget) -> bool {
        self.hashes.iter().all(|hash| agreed.secrets.contains(hash))
    }

    /// The question to somebody who knows the program already.
    pub fn question(&self, program: &str) -> String {
        format!(
            "Send it to {program} anyway? A password, a token or a key seems to stand in {}. The \
             texts go out as they are.",
            self.places()
        )
    }

    /// For the question about the program.
    pub fn warning(&self) -> String {
        format!(
            "Careful: a password, a token or a key seems to stand in {}. The texts go out as \
             they are.",
            self.places()
        )
    }

    fn places(&self) -> String {
        match &self.places[..] {
            [] => String::new(),
            [one] => one.clone(),
            [first @ .., last] => format!("{} and {last}", first.join(", ")),
        }
    }
}

/// In hexadecimal digits. The text itself stays in the engine.
fn hash(text: &str) -> String {
    let bytes = Sha256::digest(text);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
