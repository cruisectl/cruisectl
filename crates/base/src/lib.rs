//! What all parts above the rules stand on: a crate of its own.

use cruisectl_domain::{clean, domain};

pub mod adf;
pub mod blocking;
pub mod clock;
pub mod config;
pub mod crash;
pub mod family;
pub mod files;
pub mod host_names;
pub mod http;
pub mod pandoc;
pub mod paths;
pub mod ports;
pub mod protocol;
pub mod pty;
pub mod running_engine;
pub mod secrets;
pub mod service;
pub mod story_draft;
pub mod terminal;

#[cfg(test)]
mod sandbox_tests {
    crate::sandbox_players!();
}
