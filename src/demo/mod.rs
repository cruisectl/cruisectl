//! A made-up sprint to try everything without an account.

mod agents;
mod ai;
mod create;
mod data;
mod edit;
mod github;
mod ports;
mod posts;
mod sprints;

pub use ai::programs;
pub use ports::ports;

use jiff::Timestamp;

use crate::domain::rule::KeptComment;
use crate::domain::{Person, PrId, SeenCommit};

/// What the user of the demo has already looked at.
pub fn last_look(now: Timestamp) -> (PrId, SeenCommit) {
    github::last_look(now)
}

/// Who the user of the demo is on GitHub.
pub fn me() -> Person {
    github::alex()
}

/// What reviewers have said in pull requests of the demo that are merged.
pub fn review_comments(now: Timestamp) -> Vec<(PrId, Vec<KeptComment>)> {
    github::reviews::comments(now)
}

/// What a repo of the demo tells everybody who works in it: the name of the file and its text.
pub fn guide(repo: &str) -> Option<(String, String)> {
    github::reviews::guide(repo)
}

#[cfg(test)]
mod tests;
