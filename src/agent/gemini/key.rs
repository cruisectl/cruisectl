//! The key of the user for Google, and the file in which an agent gets it.

use crate::agent::typed::TypedKey;

pub(super) const KEY: TypedKey = TypedKey {
    name: "GEMINI_API_KEY",
    called: "Gemini API key",
    start: "",
    wrong: "This is no API key.",
};

/// The file with variables that Gemini CLI reads in its home.
pub(super) fn file_with(key: &str) -> String {
    format!("{}={key}\n", KEY.name)
}
