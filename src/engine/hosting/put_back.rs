//! Puts something back that was put aside, while nobody else works on its branch.

use super::shown::whole;
use crate::clean::clean;
use crate::domain::put_aside::{AsideId, PutBack};
use crate::engine::Engine;

const NO_WORKS: &str = "The database can't be read, so nobody knows whether an agent works on \
     that branch. Nothing was put back. Try again in a moment.";

impl Engine {
    /// It goes on even if nobody waits for the answer. An error is for the user.
    pub(in crate::engine) async fn put_back(&self, id: &AsideId) -> Result<PutBack, String> {
        let _at_work = self.begin_work();
        let aside = self.aside()?;
        let host = self.host().ok_or(NO_WORKS)?;
        let branch = aside.branch_aside(id).await.map_err(|why| whole(&why))?;
        let _claim = host.claim_branch(&id.repo, &branch)?;
        // With the claim, no work can begin there while this looks.
        let has_work = self.has_work(&host, |work| {
            let is_there = work.branch == branch && work.repo.eq_ignore_ascii_case(&id.repo);
            is_there && !work.phase.is_over()
        });
        if has_work.await.ok_or(NO_WORKS)? {
            return Err(has_agent(&branch));
        }
        aside.put_back(id).await.map_err(|why| whole(&why))
    }
}

fn has_agent(branch: &str) -> String {
    format!(
        "An agent works by itself on the branch {}, so nothing was put back. Finish or drop that \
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
