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

use super::agents::Known;
use start::HOSTS;
use step::Codex;

pub(super) const KNOWN: Known = Known {
    terminal: &terminal::Terminal,
    agent: Ok(&start::CodexAgent),
};

const NAME: &str = "Codex";
