//! What the user tells an agent that builds a story by itself, before it begins.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::clean::clean_draft;

/// In the words of the user, for the plan and the build. It says something, and the user can
/// see all of it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OwnWords(String);

impl OwnWords {
    /// In characters. An answer of the user can be as long.
    pub const MOST: usize = 10_000;

    /// `None` if the text says nothing. A long one is never cut, since the user would not know
    /// what is missing.
    pub fn of(text: &str) -> Result<Option<Self>, String> {
        let text = clean_draft(text);
        let text = text.trim();
        if text.chars().count() > Self::MOST {
            return Err(
                "What you tell the agent has at most 10,000 characters. Make it shorter.".into(),
            );
        }
        Ok((!text.is_empty()).then(|| Self(text.into())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// They can be about a confidential story.
impl fmt::Debug for OwnWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OwnWords(***)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(of: &str) -> Option<String> {
        let words = OwnWords::of(of).expect("not too long");
        words.map(|words| words.as_str().into())
    }

    #[test]
    fn words_stay_as_the_user_sees_them() {
        assert_eq!(
            text("  Only Visa.\r\n\r\n\t- no \u{202e}\u{1b}form \n ").as_deref(),
            Some("Only Visa.\n\n    - no form")
        );
        for nothing in ["", " \n\t ", "\u{200b}\u{1b}"] {
            assert_eq!(text(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn words_that_are_too_long_are_refused_and_never_cut() {
        let longest = "ä".repeat(OwnWords::MOST);
        assert_eq!(text(&format!(" {longest}\n")), Some(longest.clone()));
        let why = OwnWords::of(&(longest + "x")).expect_err("too long");
        assert!(why.contains("at most 10,000 characters"), "{why}");
    }

    #[test]
    fn words_are_never_printed() {
        let words = OwnWords::of("Only Visa").expect("short");
        assert_eq!(format!("{words:?}"), "Some(OwnWords(***))");
    }
}
