//! What the second agent gets: a copy in which nobody works, of one commit or of what the folder
//! has now, and what that commit has changed.

use super::failure::failed;
use super::{GitFolders, commit_of, folder_of, inspect, main_of, most_memory, tree_of};
use crate::agent::AgentPlace;
use crate::domain::Sha;
use crate::domain::work::WorkPlace;
use crate::engine::works::{Changed, Failure};
use crate::git::GitError;

impl GitFolders {
    /// Without a commit, it is what the folder has now.
    pub(super) async fn copy_for_reader(
        &self,
        work: &WorkPlace,
        commit: Option<&Sha>,
    ) -> Result<AgentPlace, Failure> {
        let (folders, folder) = self.open(work).await?;
        if !folders.store().has_sandbox() {
            return Err(failed(GitError::NoSandbox));
        }
        let commit = commit.map(commit_of).transpose()?;
        let (_, repo) = self.linked.settings_of(work).await?;
        let temps = self.temps.several().await?;
        let [copy, git, temp] = &temps;
        let copied = match &commit {
            Some(commit) => folders.copy_commit(&folder, commit, copy, git).await,
            None => folders.copy_without_given(&folder, copy, git).await,
        };
        match copied {
            // Who only reads runs nothing that needs a server.
            Ok(copied) => Ok(AgentPlace {
                most_memory: most_memory(&repo),
                is_copy: true,
                ..AgentPlace::new(&copied.git, temp.clone())
            }),
            Err(error) => {
                self.temps.delete_all(&temps).await;
                Err(failed(error))
            }
        }
    }

    pub(super) async fn changed_by(
        &self,
        work: &WorkPlace,
        commit: &Sha,
    ) -> Result<Changed, Failure> {
        let folders = self.linked.folders(&work.repo).await?;
        let folder = folder_of(&folders, work).await?;
        let (commit, main) = (commit_of(commit)?, main_of(&folders).await?);
        let tree = folders.tree_at(&folder, &commit).await.map_err(failed)?;
        let files = inspect::changes(&folders, &folder, &main, &commit).await?;
        let tree = tree_of(&tree);
        Ok(Changed { tree, files })
    }
}
