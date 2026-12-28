//! Work folders and Git folders of agents that cruisectl has put aside, since they may have
//! work that is nowhere else.
//!
//! All texts are safe to show, unless a field says otherwise.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Sha, StoryKey};

/// Names one of them for good, so that an answer of the user is never for another one.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AsideId {
    /// Such as `shop/pay`.
    pub repo: String,
    pub kind: AsideKind,
    /// The name of its folder, which has the time in it unless the agent has left it. Not safe
    /// to show.
    pub folder: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AsideKind {
    /// With all files, and with the Git folder of the agent if there was one.
    WorkFolder,
    /// Only the Git folder of an agent. Its files stayed where they were.
    AgentGit,
    /// The same, but nobody has put it aside: the user has moved or deleted the work folder,
    /// and it stayed.
    LeftByAgent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsideEntry {
    pub id: AsideId,
    pub branch: String,
    /// Of the work on this branch. Without one, the story on the board that the branch names.
    pub story: Option<StoryKey>,
    /// For what an agent has left, the time of the last change there.
    pub since: Timestamp,
    /// Nothing deletes it by itself before that, and never without a time. Later, a work folder
    /// only stays if something in it was changed after it was put aside, also if a look into it
    /// names commits: the user has agreed to lose those. The Git folder of an agent stays while
    /// it has work that is nowhere else.
    pub stays_until: Option<Timestamp>,
    pub path: String,
}

/// Something that may have work too, though nobody could look.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnreadAside {
    pub path: String,
    /// In whole sentences.
    pub why: String,
}

/// What is there from all repos.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsideList {
    /// The newest first.
    pub entries: Vec<AsideEntry>,
    pub unread: Vec<UnreadAside>,
}

/// What would be gone with one of them, as far as the last look at GitHub tells.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlyAside {
    /// Commits of the user.
    pub own: FirstOf<AsideCommit>,
    /// Commits that only the Git folder of the agent has.
    pub agent: FirstOf<AsideCommit>,
    /// Files that the agent has only staged.
    pub staged: FirstOf<String>,
    /// `None` if there are other repos among the files, so that nobody asked Git.
    pub files: Option<AsideFiles>,
    /// Other repos. They can have work of their own, and nobody looked into them.
    pub repos: FirstOf<String>,
    /// Folders so deep that nobody looked into them either.
    pub too_deep: FirstOf<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsideCommit {
    pub id: Sha,
    pub title: String,
    pub date: Option<Timestamp>,
    /// Whether it is only an earlier version of a commit on the branch.
    pub is_amended: bool,
}

/// Files without a commit. A new folder counts once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsideFiles {
    pub changed: FirstOf<String>,
    pub new: FirstOf<String>,
    pub ignored: FirstOf<String>,
}

/// The start of a list that can be long, and how many there are in all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirstOf<T> {
    pub first: Vec<T>,
    pub total: usize,
}

/// Names all that one of them has at one moment, also what no list shows, such as the time of
/// its last change. The user agrees to exactly that.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsideMark(pub String);

/// What came of the wish to delete one of them for good.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AsideDeletion {
    /// If not all of it could be deleted, `rest` is where the rest is. No list has it any more,
    /// and the next start of the engine tries again.
    Deleted { rest: Option<String> },
    /// Nothing was touched. The user hasn't agreed to this yet, or it has changed since.
    Asks {
        only: Box<OnlyAside>,
        mark: AsideMark,
    },
}

/// What came of putting one of them back. Whatever an agent had in its place since then is in
/// the list now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PutBack {
    /// The work folder is in its place again, at this path.
    WorkFolder(String),
    /// The agent has its Git folder again, for the work folder at this path.
    AgentGit(String),
    /// There was no work folder any more, so there is a new one.
    NewFolder(RescuedWork),
}

/// The commits of an agent, in a new work folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RescuedWork {
    /// Of the new work folder.
    pub path: String,
    /// They are on no branch, but each has a name below `refs/agent/kept/`.
    pub commits: FirstOf<AsideCommit>,
    /// Files that the agent has only staged. They are still only in what was put aside, which
    /// stays in the list.
    pub staged: FirstOf<String>,
    /// Other repos that the agent has made, which are only there too.
    pub repos: FirstOf<String>,
}

impl<T> FirstOf<T> {
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }
}

impl OnlyAside {
    /// Whether nothing at all would be gone.
    pub fn is_empty(&self) -> bool {
        let no_files = |files: &AsideFiles| {
            files.changed.is_empty() && files.new.is_empty() && files.ignored.is_empty()
        };
        self.own.is_empty()
            && self.agent.is_empty()
            && self.staged.is_empty()
            && self.files.as_ref().is_some_and(no_files)
            && self.repos.is_empty()
            && self.too_deep.is_empty()
    }
}
