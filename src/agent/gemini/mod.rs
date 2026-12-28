//! Gemini CLI in a terminal, with a key of the user for Google.

mod company;
mod files;
mod home;
mod key;
mod live;
mod settings;
mod start;
mod terminal;

use super::agents::Known;

pub(super) const KNOWN: Known = Known {
    terminal: &terminal::Terminal,
    agent: Ok(&start::GeminiAgent),
};
