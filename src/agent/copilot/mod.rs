//! GitHub Copilot CLI, with a token of the user that may only use Copilot.
//!
//! A login of the browser or of the GitHub CLI may do far more on GitHub, and the agent could
//! use it: GitHub's whole API has to be open for Copilot. So no other login gets here.

mod company;
mod fault;
mod files;
mod home;
mod live;
mod meter;
mod start;
mod step;
mod terminal;
#[cfg(test)]
mod tests;

use crate::domain::work::StepEnd;

use super::agents::Known;

pub(super) const KNOWN: Known = Known {
    terminal: &terminal::Terminal,
    agent: Ok(&start::CopilotAgent),
};

const NAME: &str = "Copilot CLI";

fn failed(why: impl Into<String>, again: bool) -> StepEnd {
    let why = why.into();
    StepEnd::Failed { why, again }
}
