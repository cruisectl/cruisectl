//! Gemini CLI, with a key of the user for Google.

mod company;
mod fault;
mod files;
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
    agent: Ok(&start::GeminiAgent),
};

const NAME: &str = "Gemini CLI";

fn failed(why: impl Into<String>, again: bool) -> StepEnd {
    let why = why.into();
    StepEnd::Failed { why, again }
}
