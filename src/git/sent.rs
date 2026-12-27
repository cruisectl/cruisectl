//! Notes which commits a push may have sent.
//!
//! The remote can have a push that nobody here has seen there: the connection
//! was lost, or someone deleted the branch at once. The note is in the clone of
//! the story and not in the store: a commit in the store was at the remote, and
//! others rely on that before they delete anything.

use tokio::time::{Instant, timeout_at};

use super::error::GitError;
use super::import::{drop_ref, set_ref};
use super::repo::Commit;
use super::stand_in::StandIn;
use super::state::leads_to;
use super::store::Store;

/// Then comes the commit.
const SENT: &str = "refs/agent/sent/";

impl StandIn<'_> {
    /// Tells whether the note is new.
    pub(super) async fn note_sent(&self, commit: &Commit) -> Result<bool, GitError> {
        let is_new = !self.sent().await?.contains(commit);
        set_ref(self, &format!("{SENT}{commit}"), commit).await?;
        Ok(is_new)
    }

    /// What the remote may have had in the branch of this story.
    pub(super) async fn sent(&self) -> Result<Vec<Commit>, GitError> {
        let call = self.call(["for-each-ref", "--format=%(refname)", SENT]);
        let names = self.ask(&call).await?;
        let names = String::from_utf8_lossy(&names);
        let ids = names.lines().filter_map(|name| name.strip_prefix(SENT));
        Ok(ids.filter_map(Commit::parse).collect())
    }

    pub(super) async fn forget_sent(&self, commit: &Commit) -> Result<(), GitError> {
        drop_ref(self, &format!("{SENT}{commit}")).await
    }

    /// A fetch has shown the branch at `tip`. From now on, the store remembers
    /// what the remote does with it.
    pub(super) async fn forget_arrived(&self, tip: &Commit) -> Result<(), GitError> {
        for commit in self.sent().await? {
            if leads_to(self, &commit, tip).await? {
                self.forget_sent(&commit).await?;
            }
        }
        Ok(())
    }

    async fn note_branches(&self) -> Result<(), GitError> {
        let call = self.call(["for-each-ref", "--format=%(objectname)", "refs/heads"]);
        let ids = match self.ask(&call).await {
            // One that nobody can use can't be pushed either.
            Err(GitError::Failed(why)) => {
                tracing::warn!("a story is left out, since Git can't read it: {why}");
                return Ok(());
            }
            ids => ids?,
        };
        for commit in String::from_utf8_lossy(&ids)
            .lines()
            .filter_map(Commit::parse)
        {
            let noted = self.note_sent(&commit).await;
            if let Err(error) = noted {
                // A commit that is gone can't be pushed.
                if leads_to(self, &commit, &commit).await? {
                    return Err(error);
                }
                tracing::warn!("the commit {commit} is left out: {error}");
            }
        }
        Ok(())
    }
}

impl Store {
    /// If nobody knows what the remote has removed, it could be anything that a
    /// story has. Fails if a story that could still be pushed didn't get its notes: Git hung
    /// there or needed longer than until `end`, or something was in the way.
    pub(super) async fn note_all_stories(&self, end: Instant) -> Result<(), GitError> {
        for folder in self.clones() {
            let noted = async {
                let own = StandIn::of_folder(self, &folder).await?;
                own.note_branches().await
            };
            let noted = timeout_at(end, noted).await;
            noted
                .unwrap_or(Err(GitError::TimedOut))
                .map_err(|why| GitError::NoNotes {
                    folder,
                    why: Box::new(why),
                })?;
        }
        Ok(())
    }
}
