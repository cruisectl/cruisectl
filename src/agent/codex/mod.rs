//! Codex, with a key of the user for `OpenAI`. It only works in a terminal so far.

pub(crate) mod company;
mod files;
mod home;
mod key;
mod live;
mod settings;

pub(super) use company::COMPANY;
pub(super) use home::{StepHome, login_command};
