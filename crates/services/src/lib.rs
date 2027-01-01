//! Jira, GitHub and the database: a crate of its own.

use cruisectl_base::{adf, clock, config, files, http, ports, secrets};
#[cfg(test)]
use cruisectl_base::{host_names, protocol, pty};
use cruisectl_domain::{clean, domain};

pub mod github;
pub mod jira;
pub mod store;
