//! The checks for what a repo needs before its tests and agents can start.

use std::path::{Component, Path};

use toml::de::DeTable;

use super::Checker;
use crate::config::Prepare;

impl Checker<'_> {
    pub(super) fn prepare(&mut self, repo: &DeTable<'_>) -> Prepare {
        let usual = Prepare::default();
        Prepare {
            setup: self.setup(repo),
            minutes: self.limit(repo, "setup_minutes", 1..=120, usual.minutes),
            files: self.copy_files(repo),
        }
    }

    pub(super) fn memory_gb(&mut self, repo: &DeTable<'_>) -> Option<u32> {
        repo.get("memory_gb")?;
        Some(self.limit(repo, "memory_gb", 1..=1024, 1))
    }

    fn setup(&mut self, repo: &DeTable<'_>) -> Option<String> {
        let (setup, at) = self.text(repo, "setup")?;
        if setup.trim().is_empty() {
            let message = "\"setup\" has no command. Write one, like \"npm ci\", or take the line \
                           out.";
            self.report(at, message);
            return None;
        }
        Some(setup)
    }

    fn copy_files(&mut self, repo: &DeTable<'_>) -> Vec<String> {
        let mut files = Vec::new();
        for (written, at) in self.texts(repo, "copy_files") {
            if written.contains(['*', '?']) {
                let message = format!(
                    "\"{written}\" is a pattern. Name each file on its own, since agents can read \
                     all of them."
                );
                self.report(at, message);
            } else if is_file_in_repo(&written) {
                files.push(written);
            } else {
                let message = format!(
                    "\"{written}\" is not the path of a file in the repo. Write it like .env.test \
                     or config/local.toml."
                );
                self.report(at, message);
            }
        }
        files
    }
}

/// Only by its name. Whether it is there and may be copied can change at any time.
fn is_file_in_repo(written: &str) -> bool {
    let is_plain = |part: Component<'_>| match part {
        Component::CurDir => true,
        Component::Normal(name) => !name.eq_ignore_ascii_case(".git"),
        _ => false,
    };
    let path = Path::new(written);
    path.file_name().is_some()
        && !written.ends_with('/')
        && !written.ends_with("/.")
        && !written.starts_with('~')
        && !written.contains('\0')
        && path.components().all(is_plain)
}

#[cfg(test)]
#[path = "prepare_tests.rs"]
mod tests;
