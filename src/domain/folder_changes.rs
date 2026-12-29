//! What the work folder of a story has changed, before there is a pull request.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::put_aside::FirstOf;
use super::work::WorkId;
use super::{Changes, NotedBranch, Sha};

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
    /// What has changed or can have changed, and isn't in there.
    pub left_out: FirstOf<LeftOutFile>,
}

impl FolderChanges {
    /// What notes on them belong to. GitHub doesn't tell large and small letters of a repo
    /// apart, and the settings can have either.
    pub fn noted_branch(&self) -> NotedBranch {
        NotedBranch {
            repo: self.repo.to_ascii_lowercase(),
            branch: self.branch.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOutFile {
    /// `None` if the name itself has something that nobody may see.
    pub path: Option<String>,
    pub why: WhyLeftOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WhyLeftOut {
    /// It looks like a key or a login, now or before.
    LooksPrivate,
    /// It has a login that an agent works with, in its lines or its name.
    AgentLogin,
    /// The user has told Git not to look at it.
    Hidden,
    /// Git doesn't take it, so no commit can have it.
    NotForGit,
    /// A folder with a repo of its own. Nobody looks into it.
    OtherRepo,
    /// It isn't as empty as cruisectl leaves its folder. Nobody looks into it either.
    Submodule,
}
