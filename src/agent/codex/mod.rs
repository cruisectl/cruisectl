//! Codex, with a key of the user for `OpenAI`.

mod company;
mod fault;
mod files;
mod home;
mod key;
mod live;
mod settings;
mod start;
mod step;
#[cfg(test)]
mod tests;
mod thread;

use crate::domain::work::StepEnd;

pub(super) use company::COMPANY;
pub(super) use home::{StepHome, login_command};
pub(super) use start::HOSTS;
pub(super) use step::Codex;

const NAME: &str = "Codex";

fn failed(why: impl Into<String>, again: bool) -> StepEnd {
    let why = why.into();
    StepEnd::Failed { why, again }
}
