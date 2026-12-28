//! Codex names its conversations itself. So this keeps the name beside the conversation,
//! where no agent can change it.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::agent::{plain, steps};
use crate::files;

const FILE: &str = "thread.json";
/// Codex puts a conversation into a folder for its year, month and day.
const DEPTH: usize = 3;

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
    steps::find(sessions, end, DEPTH)
}
