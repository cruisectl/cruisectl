//! What a repo tells everybody who works in it.

use async_trait::async_trait;

use super::beside::Beside;
use super::failure::without_work;
use super::{GitFolders, failed, main_of, without_stop};
use crate::engine::works::{Failure, Guide};
use crate::git::{GitError, WorkFolders};

const GUIDES: [&str; 3] = ["CLAUDE.md", "GEMINI.md", "AGENTS.md"];

#[async_trait]
pub trait RepoGuides: Send + Sync {
    /// As the main branch of the remote has it now. Nobody works in the repo for this.
    async fn guide_of(&self, repo: &str) -> Result<Guide, Failure>;
}

#[async_trait]
impl RepoGuides for GitFolders {
    async fn guide_of(&self, repo: &str) -> Result<Guide, Failure> {
        read(&self.linked.newest(repo).await?).await
    }
}

/// Runs on the thread of the work folders.
#[async_trait]
impl RepoGuides for Beside<GitFolders> {
    async fn guide_of(&self, repo: &str) -> Result<Guide, Failure> {
        let repo = repo.to_string();
        self.run(|inner| async move { inner.guide_of(&repo).await })
            .await
            .map_err(without_work)
    }
}

/// As the main branch has it since somebody last asked the remote.
pub(super) async fn read(folders: &WorkFolders) -> Result<Guide, Failure> {
    let main = main_of(folders).await?;
    let mut guide = Guide::default();
    for name in GUIDES {
        match folders.store().file_at(&main, name).await {
            Ok(Some(text)) => guide.files.push((name.into(), text)),
            Ok(None) => {}
            Err(GitError::File { why, .. }) => {
                let why = without_stop(&why);
                guide.left_out.push(format!("{name}, since {why}"));
            }
            Err(error) => return Err(failed(error)),
        }
    }
    Ok(guide)
}
