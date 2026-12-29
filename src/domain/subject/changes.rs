//! The changed files of a pull request.

use serde::{Deserialize, Serialize};

use crate::domain::{Hunk, Sha};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    /// The commit that the changes lead to. Notes on lines are about this one.
    pub head: Sha,
    pub files: Vec<FileChange>,
    /// Whether there are more files than GitHub tells.
    pub is_cut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileChange {
    /// As it can be shown.
    pub path: String,
    /// The real path has something that can't be shown, so `path` may name another file.
    pub has_odd_path: bool,
    /// Only if it was renamed or copied.
    pub old_path: Option<String>,
    /// The real one has something that can't be shown.
    pub has_odd_old_path: bool,
    pub kind: ChangeKind,
    pub added: u32,
    pub removed: u32,
    pub body: ChangeBody,
}

impl FileChange {
    /// Whether anybody has counted its lines.
    pub fn has_sizes(&self) -> bool {
        let is_unread = matches!(self.body, ChangeBody::TooLarge | ChangeBody::Unreadable);
        !is_unread || self.added > 0 || self.removed > 0
    }

    /// How many of its lines have hidden characters, added or not.
    pub fn lines_with_hidden(&self) -> usize {
        let ChangeBody::Rows(hunks) = &self.body else {
            return 0;
        };
        let rows = hunks.iter().flat_map(|hunk| &hunk.lines);
        rows.filter(|row| row.named.is_some()).count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
    Renamed,
    Copied,
    /// Such as only another mode, or something new to cruisectl.
    Other,
}

/// The changed lines, or why there are none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeBody {
    /// None if the file is empty.
    Rows(Vec<Hunk>),
    OnlyRenamed,
    TooLarge,
    Binary,
    /// GitHub sent none and doesn't say why.
    NoPatch,
    /// GitHub sent some that make no sense to us.
    Unreadable,
}
