//! Everything below the engine: a crate of its own.

pub use cruisectl_domain::{clean, domain};

pub mod adf;
pub mod agent;
pub mod ai;
pub mod blocking;
pub mod clock;
pub mod config;
pub mod crash;
pub mod demo;
pub mod family;
pub mod files;
pub mod git;
pub mod github;
pub mod host_names;
pub mod http;
pub mod jira;
pub mod pandoc;
pub mod paths;
pub mod ports;
pub mod protocol;
pub mod pty;
pub mod ready;
pub mod replies;
pub mod running_engine;
pub mod secrets;
pub mod service;
pub mod store;
pub mod story_draft;
pub mod terminal;
