//! The newest commit of a story, to find out what a step did before it was cut off.

use std::ffi::OsStr;
use std::path::Path;

use super::blobs::one_line;
use super::error::GitError;
use super::repo::Commit;
use super::stand_in::StandIn;
use super::tree::{Tree, tip_of, tree_of};
use super::work_folder::{WorkFolder, WorkFolders, read_branch};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newest {
    pub commit: Commit,
    /// A merge has two, first the one of the branch.
    pub parents: Vec<Commit>,
    /// The files of the commit, whatever is in the work folder.
    pub tree: Tree,
}

impl WorkFolders {
    /// The newest commit on the branch of the story, whatever is checked out. One that
    /// an agent has made counts once it was imported.
    pub async fn newest(&self, folder: &WorkFolder) -> Result<Newest, GitError> {
        self.check(folder).await?;
        self.finish_import(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let commit = tip_of(&own, folder).await?;
        let call = own.call(["rev-list", "--parents", "--max-count=1", commit.as_str()]);
        let line = one_line(&own.ask(&call).await?);
        let parents = line.split(' ').skip(1).filter_map(Commit::parse);
        Ok(Newest {
            parents: parents.collect(),
            tree: tree_of(&own, &commit).await?,
            commit,
        })
    }

    /// The work folder of this branch, if there is one.
    pub async fn find(&self, branch: &str) -> Result<Option<WorkFolder>, GitError> {
        self.check_name(branch)?;
        self.if_there(self.folder_of(branch)).await
    }

    /// The work folder at this path, if there is one. It only looks, unlike
    /// [`WorkFolders::list`].
    pub async fn at(&self, path: &Path) -> Result<Option<WorkFolder>, GitError> {
        let Some(name) = path.file_name().and_then(OsStr::to_str) else {
            return Ok(None);
        };
        let branch = read_branch(&self.names(), name)?;
        let folder = branch.map(|branch| self.folder_of(&branch));
        match folder.filter(|folder| folder.path == path) {
            Some(folder) => self.if_there(folder).await,
            None => Ok(None),
        }
    }

    async fn if_there(&self, folder: WorkFolder) -> Result<Option<WorkFolder>, GitError> {
        match self.check(&folder).await {
            Ok(()) => Ok(Some(folder)),
            Err(GitError::Missing(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}
