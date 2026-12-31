//! What all forms share in which the user writes why something can stay as it is.

use super::fields::Fields;
use crate::domain::pr_text::fits_as_reason;
use crate::ui::text::clean;

/// For the reason, with a row above it that says who reads it, and an empty one.
pub const ROWS_OF_REASON: u16 = 4;
/// The name of the only field.
pub const REASON: &str = "Reason";
pub const PUBLIC: &str = "Others can read your reason in the pull request.";

pub const NOT_HERE: &str = "Wait until all of it is here.";
pub const NOT_READ: &str = "Read it to the end first.";
pub const CHANGED: &str = "Something else is shown now. Read it before you send your reason.";
pub const SETTLED: &str = "This isn't asked any more, so there is nothing left to answer.";
const EMPTY: &str = "Write why this is fine.";
const TOO_LONG: &str = "The pull request shows at most 300 characters of it. Make it shorter.";

/// Only the reason, and the row that sends it. `usual` is there from the start.
pub fn reason_field(usual: &str) -> Fields {
    Fields::default()
        .long_or(REASON, usual, "Say why this is fine.")
        .and_send()
}

/// What to say of a reason that tells nobody anything.
pub fn why_empty(reason: &str) -> Option<&'static str> {
    let says_nothing = !clean(reason).contains(char::is_alphanumeric);
    says_nothing.then_some(EMPTY)
}

/// What to say of a reason that can't stand in a pull request.
pub fn why_not_public(reason: &str) -> Option<&'static str> {
    why_empty(reason).or_else(|| (!fits_as_reason(reason)).then_some(TOO_LONG))
}
