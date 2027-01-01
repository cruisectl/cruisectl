//! Jira, GitHub, Git, the database and the agents: a crate of its own.

use cruisectl_base::{
    adf, clock, config, family, files, http, paths, ports, pty, secrets, story_draft,
};
#[cfg(test)]
use cruisectl_base::{host_names, protocol, terminal};
use cruisectl_domain::{clean, domain};

pub mod agent;
pub mod ai;
pub mod demo;
pub mod git;
pub mod github;
pub mod jira;
pub mod ready;
pub mod replies;
pub mod store;

#[cfg(test)]
mod sandbox_tests {
    cruisectl_base::sandbox_players!();
}
