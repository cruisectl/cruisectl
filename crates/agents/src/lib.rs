//! Coding agents and the other questions to an AI: a crate of its own.

#[cfg(test)]
use cruisectl_base::terminal;
use cruisectl_base::{adf, config, family, files, http, paths, pty, secrets, story_draft};
use cruisectl_domain::{clean, domain};
use cruisectl_git::git;

pub mod agent;
pub mod ai;
pub mod ready;
pub mod replies;

#[cfg(test)]
mod sandbox_tests {
    cruisectl_base::sandbox_players!();
}
