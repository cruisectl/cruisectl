//! What happened to a pull request between two commits.

use serde::{Deserialize, Serialize};

use super::Changes;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Since {
    /// Everything that came on top. It can have files that aren't in the pull request, for
    /// example from a merge.
    Added(Changes),
    /// The older commit isn't part of the branch any more, so nobody can tell what is new.
    Rewritten,
    /// GitHub doesn't have the older commit any more.
    Gone,
}
