//! Marks a part of a form that an agent has to name, although it may be `null`.
//!
//! The programs that read the last message count a missing part that may be `null` as `null`.
//! That is wrong where `null` means a success or a yes, so such a part carries this mark. It is a
//! `$comment`, which every JSON Schema allows, since some agent programs refuse words that they
//! don't know.

use serde_json::Value;

/// The text of the mark.
pub const MARK: &str = "A missing part is not the same as null: say it.";

/// The part, as one that cannot be left out.
pub fn must_say(mut part: Value) -> Value {
    part["$comment"] = MARK.into();
    part
}

/// Whether a part of a form is marked.
pub fn is_marked(part: &Value) -> bool {
    part["$comment"] == MARK
}
