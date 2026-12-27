//! Codex names its conversations itself. So this keeps the name beside the conversation,
//! where no agent can change it.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::agent::plain;
use crate::files;

const FILE: &str = "thread.json";
/// Codex puts a conversation into a folder for its year, month and day.
const DEPTH: usize = 3;
/// An agent can put more there, but nobody waits for that.
const MOST_FILES: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::agent) struct Thread {
    pub id: Uuid,
    /// What it had used up at the end of the last step. `None` if nobody knows.
    pub tokens: Option<u64>,
}

impl Thread {
    pub fn read(own: &Path) -> Option<Self> {
        serde_json::from_slice(&plain::read(&own.join(FILE)).ok()?).ok()
    }

    pub fn save(&self, own: &Path) -> io::Result<()> {
        files::replace(&own.join(FILE), &serde_json::to_string(self)?)
    }

    /// The next step begins a new conversation then.
    pub fn forget(own: &Path) -> io::Result<()> {
        match fs::remove_file(own.join(FILE)) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Where Codex has it among these. Without it, Codex would end with an error.
    pub fn file_in(&self, sessions: &Path) -> Option<PathBuf> {
        find(sessions, &format!("-{}.jsonl", self.id))
    }
}

/// The first conversation whose name ends like this.
pub(super) fn find(sessions: &Path, end: &str) -> Option<PathBuf> {
    find_in(sessions, end, DEPTH, &mut { MOST_FILES })
}

fn find_in(folder: &Path, end: &str, depth: usize, left: &mut usize) -> Option<PathBuf> {
    for entry in fs::read_dir(folder).ok()?.flatten() {
        if *left == 0 {
            return None;
        }
        *left -= 1;
        // This doesn't follow links.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        if depth == 0 && kind.is_file() && name.to_string_lossy().ends_with(end) {
            return Some(entry.path());
        }
        if depth > 0
            && kind.is_dir()
            && let Some(file) = find_in(&entry.path(), end, depth - 1, left)
        {
            return Some(file);
        }
    }
    None
}
