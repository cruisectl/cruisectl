//! Ends a merge of the main branch that waits in a work folder, for a user who asks for it, while
//! nobody else works there.

use std::sync::Arc;

use super::HalfMerges;
use super::live::HeldBy;
use super::put_back::NO_WORKS;
use super::shown::whole;
use crate::domain::half_merge::{MergeAt, MergeEnd, MergeEnded, MergeFolder};
use crate::engine::Engine;

const MADE_UP: &str = "In the demo, this merge is only made up, so nothing was changed.";

impl Engine {
    /// Only looks, also beside an agent. An error is for the user.
    pub(in crate::engine) async fn merge_folder(
        &self,
        at: &MergeAt,
    ) -> Result<Option<MergeFolder>, String> {
        let folder = self.merges()?.look_at_merge(at).await;
        folder.map_err(|why| whole(&why))
    }

    /// It goes on even if nobody waits for the answer. An error is for the user.
    pub(in crate::engine) async fn end_merge(
        &self,
        at: &MergeAt,
        how: &MergeEnd,
    ) -> Result<MergeEnded, String> {
        let _at_work = self.begin_work();
        let merges = self.merges()?;
        let host = self.host().ok_or(NO_WORKS)?;
        let _claim = self
            .claim_alone(&host, &at.repo, &at.branch, HeldBy::User)
            .await?;
        merges.end(at, how).await.map_err(|why| whole(&why))
    }

    fn merges(&self) -> Result<Arc<dyn HalfMerges>, String> {
        let merges = self.host().and_then(|host| host.merges.clone());
        merges.ok_or_else(|| MADE_UP.into())
    }
}
