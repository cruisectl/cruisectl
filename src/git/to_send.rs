//! What a push of the branch of a story would send, before anybody says yes to it.

use super::error::GitError;
use super::lost::{LostCommit, lost_commits};
use super::repo::Commit;
use super::stand_in::StandIn;
use super::state::leads_to;
use super::tree::tip_of;
use super::work_folder::{WorkFolder, WorkFolders, is_shared};

/// The remote has commits on the branch that aren't here, so it wouldn't take it.
pub(super) const BEHIND: &str = "it has commits that yours lacks (non-fast-forward)";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToSend {
    /// The newest commit of the branch, for [`WorkFolders::push`].
    pub commit: Commit,
    /// Those that the branch at the remote would get, the newest first. If there is no such
    /// branch yet, those that the default branch lacks.
    pub commits: Vec<LostCommit>,
}

impl WorkFolders {
    /// Compares with what the remote had at the last fetch, so fetch first. It changes nothing.
    /// Whether a push may send them, [`WorkFolders::check_before_push`] says.
    pub async fn to_send(&self, folder: &WorkFolder) -> Result<ToSend, GitError> {
        let branch = &folder.branch;
        if is_shared(self.store.repo(), branch) {
            return Err(GitError::Protected(branch.clone()));
        }
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let commit = tip_of(&own, folder).await?;
        let own = self.check_tip(folder, &commit).await?;
        let theirs = self.store.tip(branch).await?;
        if let Some(theirs) = &theirs
            && !leads_to(&own, theirs, &commit).await?
        {
            return Err(GitError::Rejected(BEHIND.into()));
        }
        // Not all that the remote has: the branch there also gets what only another one has.
        let main = self.store.tip(&self.store.repo().default_branch).await?;
        let known: String = theirs
            .iter()
            .chain(&main)
            .map(|tip| format!("^{tip}\n"))
            .collect();
        let commits = lost_commits(&own, &[commit.as_str()], &known, None).await?;
        Ok(ToSend { commit, commits })
    }
}
