//! What an AI said about a pull request.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::replies::Replies;
use super::{PrId, ProposedSplit, ReviewHints, Sha};

/// The last that it said. It is only on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AboutPr<T> {
    pub pr: PrId,
    /// The commit that the pull request had then. It can have a newer one by now.
    pub head: Sha,
    /// The program that it is from, such as `Claude Code`.
    pub by: String,
    pub at: Timestamp,
    /// Hints were the first that were saved like this.
    #[serde(alias = "hints")]
    pub said: T,
}

/// For the reviewer.
pub type KnownHints = AboutPr<ReviewHints>;
/// For the author.
pub type KnownReplies = AboutPr<Replies>;
/// For the author of a change that is too big.
pub type KnownSplit = AboutPr<ProposedSplit>;
