//! The made-up sprint of the demo: a crate of its own.

use cruisectl_base::{adf, ports, pty};
use cruisectl_domain::domain;
#[cfg(test)]
use cruisectl_services::{agent, ready, replies};
use cruisectl_services::{ai, github, jira};

pub mod demo;
