//! Puts something back that was put aside, or deletes it for good, while nobody else works on
//! its branch.

use std::sync::Arc;

use super::live::{Claim, HeldBy};
use super::shown::whole;
use super::{AsideFolders, Host};
use crate::clean::clean;
use crate::domain::put_aside::{AsideDeletion, AsideId, AsideMark, PutBack};
use crate::engine::Engine;

pub(super) const NO_WORKS: &str = "The database can't be read, so nobody knows whether an agent works on \
     that branch. Nothing was changed. Try again in a moment.";

/// Nobody else can begin on its branch for as long as this is there.
struct Alone {
    aside: Arc<dyn AsideFolders>,
    _claim: Option<Claim>,
}

impl Engine {
    /// It goes on even if nobody waits for the answer. An error is for the user.
    pub(in crate::engine) async fn put_back(&self, id: &AsideId) -> Result<PutBack, String> {
        let _at_work = self.begin_work();
        let alone = self.alone_with(id).await?;
        alone.aside.put_back(id).await.map_err(|why| whole(&why))
    }

    /// The same for deleting. Without a yes to all that it has now, the answer asks for one.
    pub(in crate::engine) async fn delete_aside(
        &self,
        id: &AsideId,
        agreed: Option<&AsideMark>,
    ) -> Result<AsideDeletion, String> {
        let _at_work = self.begin_work();
        let alone = self.alone_with(id).await?;
        let deletion = alone.aside.delete_aside(id, agreed).await;
        deletion.map_err(|why| whole(&why))
    }

    async fn alone_with(&self, id: &AsideId) -> Result<Alone, String> {
        let aside = self.aside()?;
        let host = self.host().ok_or(NO_WORKS)?;
        let branch = aside.branch_aside(id).await.map_err(|why| whole(&why))?;
        let claim = self
            .claim_alone(&host, &id.repo, &branch, HeldBy::User)
            .await?;
        Ok(Alone {
            aside,
            _claim: claim,
        })
    }

    /// Fails if anybody works on the branch, or if nobody knows. Nobody else can begin there for
    /// as long as the claim is held.
    pub(super) async fn claim_alone(
        &self,
        host: &Host,
        repo: &str,
        branch: &str,
        by: HeldBy,
    ) -> Result<Option<Claim>, String> {
        let claim = host.claim_branch(repo, branch, by)?;
        // With the claim, no work can begin there while this looks.
        let has_work = self.has_work(host, |work| {
            let is_there = work.branch == branch && work.repo.eq_ignore_ascii_case(repo);
            is_there && !work.phase.is_over()
        });
        if has_work.await.ok_or(NO_WORKS)? {
            return Err(has_agent(branch));
        }
        Ok(claim)
    }
}

fn has_agent(branch: &str) -> String {
    format!(
        "An agent works by itself on the branch {}, so nothing was changed. Finish or drop that \
         work first.",
        clean(branch)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Git allows signs that turn the text around.
    #[test]
    fn a_branch_in_an_answer_is_safe_to_show() {
        let why = has_agent("feat/PAY-1-\u{202e}drac");
        assert!(why.starts_with("An agent works by itself on the branch feat/PAY-1-"));
        assert!(!why.contains('\u{202e}'), "{why}");
    }
}
