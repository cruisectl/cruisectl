//! A merge of the main branch that is neither done nor undone. It waits in a work folder.
//!
//! All texts are safe to show, unless a field says otherwise.

use serde::{Deserialize, Serialize};

use super::Sha;
use super::put_aside::FirstOf;
use super::work::LostChange;

/// The work folder in which a merge may wait.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MergeAt {
    /// Such as `shop/pay`.
    pub repo: String,
    /// As Git writes it. Not safe to show.
    pub branch: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingMerge {
    /// Of the work folder.
    pub path: String,
    pub stage: MergeStage,
    /// Both sides had changed these.
    pub files: FirstOf<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergeStage {
    /// Somebody has to solve its conflicts.
    InConflict,
    /// It or its undo ended while files were written, so some of them are of the other side.
    CutOff,
    /// Somebody has put the main branch into this one, but nobody has looked at how.
    Unchecked,
}

/// How the user wants to end it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergeEnd {
    /// Everything goes back to how it was before the merge. What would be gone is kept first.
    Undo,
    /// The user has sorted it out by hand, so only our note of it goes. As long as something is
    /// open, this needs the mark of exactly that.
    Forget(Option<MergeMark>),
}

/// Names all that is open in a merge at one moment, with all files as they are then. The user
/// agrees to exactly that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeMark(pub String);

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergeEnded {
    Undone(UndoneMerge),
    Forgotten(ForgottenMerge),
    /// Nothing was forgotten. The user hasn't agreed to this yet, or it has changed since.
    Asks {
        open: OpenInMerge,
        mark: MergeMark,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoneMerge {
    /// Of the work folder.
    pub path: String,
    /// Where the branch is again.
    pub to: Sha,
    /// Has all files as they were, and has a name below `refs/agent/kept/`. `None` if nobody had
    /// changed any since the merge.
    pub kept: Option<Sha>,
    /// These aren't in it and are still in the work folder, for example because they look like a
    /// key.
    pub left_out: FirstOf<String>,
    pub late: LateInMerge,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgottenMerge {
    /// Of the work folder.
    pub path: String,
    pub late: LateInMerge,
}

/// What others did while the merge waited.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LateInMerge {
    /// The commit from before the merge, if somebody has taken it from the branch since. It has a
    /// name below `refs/agent/kept/` too.
    pub taken_back: Option<Sha>,
    /// Somebody wrote to a file while cruisectl wrote it anew. What they wrote is beside it, in
    /// these files.
    pub rescued: FirstOf<String>,
}

/// What nobody has sorted out yet, in the work folder or on the branch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenInMerge {
    /// Files with marks of a conflict.
    pub marks: FirstOf<String>,
    /// What the main branch has changed, but isn't there. A file is here twice if the branch
    /// lacks something else than the work folder.
    pub lacking: FirstOf<LostChange>,
}
