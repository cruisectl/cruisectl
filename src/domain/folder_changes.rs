//! What the work folder of a story has changed, before there is a pull request.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::put_aside::FirstOf;
use super::work::WorkId;
use super::{Changes, Sha};

/// Whose work folder it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FolderOwner {
    Work(WorkId),
    /// An agent in a terminal, also one that has ended.
    Session(Uuid),
}

/// The files as they were at the moment of the look. An agent may change them all the time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderChanges {
    /// Such as `shop/pay`.
    pub repo: String,
    /// As Git writes it. Not safe to show.
    pub branch: String,
    /// The commit of the main branch that they are compared with.
    pub from: Sha,
    /// `head` is no commit here: it stands for exactly these files, whether somebody has
    /// committed them or not. The same files always have the same one.
    pub changes: Changes,
    /// Changed files that aren't in there, because they look like a key or a login or because
    /// they can't be read. Also folders with a repo of their own.
    pub left_out: FirstOf<String>,
}
