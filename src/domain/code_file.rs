//! A file of a pull request for the user's own editor.

use serde::{Deserialize, Serialize};

use super::{PrId, Sha};

/// A line in the changes of a pull request that the user wants to see in its file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileWish {
    pub pr: PrId,
    /// The commit whose changes the user sees.
    pub head: Sha,
    pub path: String,
    /// In that commit, from 1.
    pub line: u32,
    /// What the line says there, if that's known.
    pub text: Option<String>,
}

/// Where the file is on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundFile {
    pub path: String,
    pub line: u32,
    /// What to tell the user if it's a copy and none of their own files.
    pub copy: Option<String>,
}
