//! What the user reads from the engine and in the window, or from two parts of these rules.
//!
//! The window often says it first, and the engine says the same if that got out of date.

pub const NOTHING_TO_UNDO: &str = "Nothing to undo.";
pub const NEEDS_TITLE: &str = "The story needs a title.";
pub const NEEDS_REASON: &str = "Write why this is fine.";
pub const CHECK_TOO_LONG: &str = "A check has at most 2,000 characters. Make it shorter.";
pub const NEEDS_ENVIRONMENT: &str = "Choose an environment first.";
/// The engine would act on GitHub for somebody else than the user saw.
pub const OTHER_LOGIN: &str = "You are logged in to GitHub as somebody else now. Look at it again \
                               first.";
pub const LOST_FINDINGS: &str = "Some of what the review has found can't be read any more.";
/// Jira does that by itself when somebody logs time.
pub const ESTIMATE_GOES_DOWN: &str = "The remaining estimate goes down by the same time.";
/// About a page that an engine or an AI put together.
pub const HAS_GAPS: &str = "Not everything could be read.";
/// Above what is missing.
pub const THE_GAPS: &str = "Not everything could be read:";
