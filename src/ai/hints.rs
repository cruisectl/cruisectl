//! Asks an AI what a reviewer should know about the pull request of a colleague: what it
//! does, whether it does what its story asks for, and where to look closely.

use serde_json::Value;

use super::{Job, Shape};
use crate::domain::{Changes, ReviewHints, StoryDetails};

/// What an AI gets to help a reviewer.
#[derive(Clone, Copy, Debug)]
pub struct ToReviewWithHints<'a> {
    pub title: &'a str,
    pub text: &'a str,
    /// `None` only if it has none. One that couldn't be read is something else.
    pub story: Option<&'a StoryDetails>,
    pub changes: &'a Changes,
}

/// It doesn't tell what the answer was, because that may be confidential.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("The AI didn't answer as asked, so there are no hints. Try again.")]
pub struct BadHints;

/// `None` if there is no line that an AI may get, so that nobody pays for nothing.
pub fn hints_job(_about: &ToReviewWithHints) -> Option<Job> {
    Some(Job {
        instructions: String::new(),
        data: Value::Null,
        shape: Shape::Flag,
    })
}

pub fn read_hints(_answer: &Value, _about: &ToReviewWithHints) -> Result<ReviewHints, BadHints> {
    Err(BadHints)
}

#[cfg(test)]
mod tests;
