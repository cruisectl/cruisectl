//! The made-up sprint of the demo: a crate of its own.

use cruisectl_agents::ai;
#[cfg(test)]
use cruisectl_agents::{agent, ready, replies};
use cruisectl_base::{adf, ports, pty};
use cruisectl_domain::domain;
use cruisectl_services::{github, jira};

pub mod demo;
