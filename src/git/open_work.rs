//! What an agent that still runs has not saved yet: files without a commit, and commits
//! that the remote doesn't have.

use std::fmt::Write;
use std::time::Duration;

use tokio::time::timeout;

use super::error::GitError;
use super::program::failure;
use super::remove::{has_more, repos_of_agent};
use super::repo::Commit;
use super::stand_in::StandIn;
use super::state::look;
use super::work_folder::{WorkFolder, WorkFolders};

/// The user waits for the answer.
const MOST_TIME: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenWork {
    /// New and changed files that are not committed. A new folder counts once.
    pub files: usize,
    /// Commits below what the agent has checked out that the remote didn't have at the
    /// last fetch.
    pub commits: usize,
    /// Whether it has more commits on other branches or in a stash.
    pub has_more: bool,
    /// Whether it has further worktrees or submodules. Nobody looks into those.
    pub has_repos: bool,
}

impl WorkFolders {
    /// Looks with the Git folder of the agent: only that one knows its commits, as long as
    /// they are not imported. It changes nothing, so the agent can go on meanwhile.
    pub async fn open_work(&self, folder: &WorkFolder) -> Result<OpenWork, GitError> {
        let looked = timeout(MOST_TIME, self.open_work_of_agent(folder)).await;
        looked.unwrap_or(Err(GitError::TimedOut))
    }

    async fn open_work_of_agent(&self, folder: &WorkFolder) -> Result<OpenWork, GitError> {
        if !self.store.git.has_sandbox() {
            return Err(GitError::NoSandbox);
        }
        self.check(folder).await?;
        let git = self.agent_of(&folder.branch);
        if !git.exists() {
            return Err(GitError::Missing(git));
        }
        let theirs = StandIn::of_agent_at_work(&self.store, &git, &folder.path).await?;
        let status = look(&folder.path, &theirs).await?;
        let mut known = self.store.without_known().await?;
        let commits = match &status.commit {
            Some(commit) => count(&theirs, commit, &known).await?,
            None => 0,
        };
        if let Some(commit) = &status.commit {
            let _ = writeln!(known, "^{commit}");
        }
        Ok(OpenWork {
            files: status.changed.len() + status.untracked.len(),
            commits,
            has_more: has_more(&theirs, &["--all"], &known).await?,
            has_repos: repos_of_agent(&git).await?.len() > 1000,
        })
    }
}

/// How many commits lead to this one that are not `known`.
async fn count(theirs: &StandIn<'_>, commit: &Commit, known: &str) -> Result<usize, GitError> {
    let list = theirs.list(format!("{commit}\n{known}").as_bytes())?;
    let words = ["rev-list", "--count", "--ignore-missing", "--stdin"];
    let answer = theirs
        .answer(&theirs.call(words).long().input(list))
        .await?;
    let count = String::from_utf8_lossy(&answer.text).trim().parse().ok();
    // A number that comes with a complaint could be too low.
    let is_whole = answer.code == Some(0) && answer.errors.is_empty();
    count.filter(|_| is_whole).ok_or_else(|| failure(&answer))
}
