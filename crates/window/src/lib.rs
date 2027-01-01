//! The window, with all its pages, forms and keys: a crate of its own.

pub use cruisectl_base::{
    blocking, config, crash, files, pandoc, paths, ports, protocol, running_engine, secrets,
    story_draft, terminal,
};
#[cfg(test)]
use cruisectl_demo::demo;
pub use cruisectl_domain::{clean, columns, domain};

pub mod ui;
