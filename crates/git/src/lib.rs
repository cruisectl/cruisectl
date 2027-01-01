//! Git: a crate of its own.

#[cfg(test)]
use cruisectl_base::config;
use cruisectl_base::{files, paths, pty};
use cruisectl_domain::{clean, domain};

pub mod git;

#[cfg(test)]
mod sandbox_tests {
    cruisectl_base::sandbox_players!();
}
