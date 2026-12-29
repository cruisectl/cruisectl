//! Fixes that an agent makes for a comment of a colleague. They stay on this computer until the
//! user takes one over.

mod make;

use std::sync::Arc;

use async_trait::async_trait;

pub use self::make::{Comment, Fix, FixMaker, FixMeans, FixRules, How, Made, NoFix, Ran, ToMake};
use super::works::{Failure, Folders, Start};
use crate::domain::Sha;
use crate::domain::work::{WorkId, WorkPlace};

/// Each fix has a place of its own, apart from all work folders. So there can be several for one
/// branch, also beside a work on it, and to drop one touches nothing else.
///
/// The branch in the [`WorkPlace`] of a fix is that of the pull request.
#[async_trait]
pub trait FixFolders: Send + Sync {
    /// The steps of a work, in the place of this fix. All of them but [`Folders::make`] and
    /// [`Folders::make_part`] fit, since a fix doesn't begin at the main branch.
    fn of_fix(&self, id: &WorkId) -> Arc<dyn Folders>;

    /// Makes the folder at this commit, if it is still the newest one of the branch on GitHub.
    /// After a crash it takes the one that is there, if nothing has changed in it.
    async fn begin_fix(&self, fix: &WorkPlace, head: &Sha) -> Result<Start, Failure>;

    /// Deletes all of it, also what was changed in there. It is fine if nothing is there.
    async fn drop_fix(&self, id: &WorkId) -> Result<(), Failure>;

    /// Drops all fixes but these, such as one that was never noted because of a crash. Only for the
    /// start, or it could hit one that begins right now.
    async fn keep_fixes(&self, known: &[WorkId]);
}
