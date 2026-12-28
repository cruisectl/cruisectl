//! Codex, with a key of the user for `OpenAI`.

pub(crate) mod company;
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
mod thread;

use crate::domain::work::StepEnd;

use super::agents::Known;
use start::HOSTS;
use step::Codex;

pub(super) const KNOWN: Known = Known {
    terminal: &terminal::Terminal,
    agent: Ok(&start::CodexAgent),
};

const NAME: &str = "Codex";

fn failed(why: impl Into<String>, again: bool) -> StepEnd {
    let why = why.into();
    StepEnd::Failed { why, again }
}
