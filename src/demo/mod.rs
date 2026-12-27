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

use crate::domain::{PrId, SeenCommit};

/// What the user of the demo has already looked at.
pub fn last_look(now: Timestamp) -> (PrId, SeenCommit) {
    github::last_look(now)
}

#[cfg(test)]
mod tests;
