//! Antigravity CLI, with a key of the user for Google.
//!
//! In its work folder, it runs the hooks and servers that a repo names, and by itself it asks
//! nobody before that. So it starts in an empty folder, and only our description of its agent
//! names the work folder.

mod company;
mod fault;
mod home;
mod key;
mod live;
mod meter;
mod settings;
mod start;
mod step;
mod terminal;
#[cfg(test)]
mod tests;

use crate::domain::work::StepEnd;

use super::agents::Known;

pub(super) const KNOWN: Known = Known {
    terminal: &terminal::Terminal,
    agent: Ok(&start::AntigravityAgent),
};

const NAME: &str = "Antigravity CLI";

fn failed(why: impl Into<String>, again: bool) -> StepEnd {
    let why = why.into();
    StepEnd::Failed { why, again }
}
