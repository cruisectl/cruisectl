//! Fixes that an agent makes for a comment of a colleague. They stay on this computer until the
//! user takes one over.

mod make;

use std::sync::Arc;

use async_trait::async_trait;

pub use self::make::{Comment, Fix, FixMaker, FixMeans, FixRules, How, Made, NoFix, Ran, ToMake};
use super::works::{Failure, FolderHands, Start};
use crate::domain::Sha;
use crate::domain::work::{Tree, WorkId, WorkPlace};

/// What an agent has made for a comment.
#[derive(Debug, PartialEq, Eq)]
pub struct Taken {
    /// `None` if no file is different.
    pub commit: Option<Sha>,
    /// The files as they are now.
    pub tree: Tree,
    /// What isn't in the commit, in whole sentences.
    pub to_know: Vec<String>,
}

/// Each fix has a place of its own, apart from all work folders. So there can be several for one
/// branch, also beside a work on it, and to drop one touches nothing else.
///
/// The branch in the [`WorkPlace`] of a fix is that of the pull request.
#[async_trait]
pub trait FixFolders: Send + Sync {
    /// The steps of a work, in the place of this fix. All of them but [`FolderHands::make`] and
    /// [`FolderHands::make_part`] fit, since a fix doesn't begin at the main branch.
    fn of_fix(&self, id: &WorkId) -> Arc<dyn FolderHands>;

    /// Makes the folder at this commit, if it is still the newest one of the branch on GitHub.
    /// After a crash it takes the one that is there, if that is at this commit too, nothing has
    /// changed in it and no agent runs in it any more.
    async fn begin_fix(&self, fix: &WorkPlace, head: &Sha) -> Result<Start, Failure>;

    /// Makes one commit at `head` of all files that the agent has changed. Commits that it has
    /// made itself stay in a Git folder of its own. The reasons fit a folder that is deleted then.
    async fn take_fix(&self, fix: &WorkPlace, head: &Sha, message: &str) -> Result<Taken, Failure>;

    /// Deletes all of it, also what was changed in there. It is fine if nothing is there. If not
    /// all can be deleted, the fix is gone nevertheless, unless a program is still in there. The
    /// rest goes with the next try, or at the next start.
    async fn drop_fix(&self, id: &WorkId) -> Result<(), Failure>;

    /// Drops all fixes but these, such as one that was never noted because of a crash. Only for the
    /// start, and none may begin before this is done, or it could hit that one.
    async fn keep_fixes(&self, known: &[WorkId]);
}
