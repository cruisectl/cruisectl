//! The window, with all its pages, forms and keys: a crate of its own.

pub use cruisectl_domain::{clean, columns, domain};
pub use cruisectl_services::{
    blocking, config, crash, demo, files, pandoc, paths, ports, protocol, running_engine, secrets,
    story_draft, terminal,
};

pub mod ui;
