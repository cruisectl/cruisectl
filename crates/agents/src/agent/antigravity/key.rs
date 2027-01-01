//! The key of the user for Google.

use crate::agent::typed::TypedKey;

/// Who has to know it.
pub(super) const SERVICE: &str = "Google";

pub(super) const KEY: TypedKey = TypedKey {
    name: "GEMINI_API_KEY",
    called: "Gemini API key",
    start: "",
    wrong: "This is no API key.",
};
