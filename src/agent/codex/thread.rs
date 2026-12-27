//! Codex names its conversations itself. So this keeps the name beside the conversation,
//! where no agent can change it.

use std::fs;
use std::io;
use std::path::Path;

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

    /// Whether Codex still has it among these. Otherwise it would end with an error.
    pub fn is_in(&self, sessions: &Path) -> bool {
        let end = format!("-{}.jsonl", self.id);
        let mut left = MOST_FILES;
        has_file(sessions, &end, DEPTH, &mut left)
    }
}

fn has_file(folder: &Path, end: &str, depth: usize, left: &mut usize) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    for entry in entries.flatten() {
        if *left == 0 {
            return false;
        }
        *left -= 1;
        // This doesn't follow links.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        if depth == 0 && kind.is_file() && name.to_string_lossy().ends_with(end) {
            return true;
        }
        if depth > 0 && kind.is_dir() && has_file(&entry.path(), end, depth - 1, left) {
            return true;
        }
    }
    false
}
