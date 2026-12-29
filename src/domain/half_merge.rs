//! A merge of the main branch that is neither done nor undone. It waits in a work folder.
//!
//! All texts are safe to show, unless a field says otherwise.

use jiff::Timestamp;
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

/// What a look into this work folder has found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeFolder {
    pub path: String,
    /// `None` if no merge waits.
    pub waiting: Option<WaitingMerge>,
    /// Commits that were kept because no branch had them, the newest first: what an undo or a
    /// merge would have lost, or work of an agent from an older work folder. They stay after the
    /// merge is ended, so nobody has to remember the answer to that. An error says why nobody
    /// could read all of it.
    pub kept: Result<FirstOf<KeptWork>, String>,
}

/// A commit with a name below `refs/agent/kept/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptWork {
    pub id: Sha,
    pub title: String,
    pub date: Option<Timestamp>,
    /// So many more commits come with it that no branch has.
    pub others: usize,
    /// Somebody has taken it over since, so it isn't only here any more.
    pub is_on_branch: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingMerge {
    pub stage: MergeStage,
    /// Both sides had changed these.
    pub files: FirstOf<String>,
    /// So many commits were made since it began, without those of the main branch. An undo takes
    /// them from the branch, or one that was cut off has done so.
    pub commits: usize,
    /// Why it can't be ended right now, and what to do about that. A sentence.
    pub in_the_way: Option<String>,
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
    /// Has the files as they were, and all commits that the branch no longer has. Empty if nobody
    /// had changed or committed anything since the merge.
    pub kept: KeptOfMerge,
    /// So many commits were made since the merge began, without those of the main branch. The
    /// branch no longer has them.
    pub commits: usize,
    /// The agent had commits that would have come back, so its Git folder is with what was put
    /// aside now.
    pub is_agent_aside: bool,
    /// These aren't in it and are still in the work folder, for example because they look like a
    /// key.
    pub left_out: FirstOf<String>,
    pub late: LateInMerge,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgottenMerge {
    /// Of the work folder.
    pub path: String,
    /// What an undo that was cut off has kept before. The work folder can lack it.
    pub kept: KeptOfMerge,
    pub late: LateInMerge,
}

/// Commits that undos of one merge have made, the newest last. Each has a name below
/// `refs/agent/kept/`.
///
/// There are several if an undo was cut off: some files were back already when the next one began,
/// so what was in them is only in an older commit.
pub type KeptOfMerge = Vec<Sha>;

/// What others did while the merge waited.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LateInMerge {
    /// The commit from before the merge, if somebody has taken it from the branch since. It has a
    /// name below `refs/agent/kept/` too. After an undo that was cut off, there can be several.
    pub taken_back: Vec<Sha>,
    /// Somebody wrote to a file while cruisectl wrote it anew. What they wrote is beside it, in
    /// these files.
    pub rescued: FirstOf<String>,
}

/// What nobody has sorted out yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenInMerge {
    /// Files with marks of a conflict in the work folder.
    pub marks: FirstOf<String>,
    /// What the main branch has changed, but the work folder lacks. The next commit would take it
    /// back.
    pub lacking: FirstOf<LostChange>,
    /// Files that are sorted out in the work folder, but not on the branch yet. Nothing in them
    /// is lost, they only have to be committed.
    pub uncommitted: FirstOf<String>,
}
