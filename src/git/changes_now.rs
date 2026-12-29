//! What the files of a work folder have changed, as they are right now.

use std::collections::HashSet;
use std::path::PathBuf;

use super::compare::{FilePair, pairs, parted};
use super::error::GitError;
use super::nested::guard;
use super::repo::Commit;
use super::stand_in::StandIn;
use super::state::on_branch;
use super::tree::{Purpose, Tree, sorted, tip_of};
use super::work_folder::{WorkFolder, WorkFolders};

/// What [`WorkFolders::changes_now`] has found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangesNow {
    /// The commit of main that the files are compared with.
    pub from: Commit,
    /// The files as a commit would have them. The same files always have the same one.
    pub files: Tree,
    pub changes: Vec<FilePair>,
    /// Changed files whose text nobody shows, because they look like a key or a login or
    /// because Git can't have them. Also the folders of other repos.
    pub left_out: Vec<PathBuf>,
}

impl WorkFolders {
    /// What the files have changed since the branch and `main` parted, whether somebody has
    /// committed that or not. What came from main doesn't count, also not while a merge of it
    /// waits.
    ///
    /// An agent may be running: it takes nothing over from it, and waits for nobody. It reads
    /// every file that Git knows, so in a very large repo it takes a while. Files that Git
    /// ignores aren't there, also if the agent has committed them.
    pub async fn changes_now(
        &self,
        folder: &WorkFolder,
        main: &Commit,
    ) -> Result<ChangesNow, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        // An agent can have made a repo in there, and Git must not go into that.
        guard(folder, &own, true).await?;
        if !on_branch(&own, &folder.branch).await? {
            return Err(GitError::OtherHead);
        }
        let half = self.read_half(&own, folder).await?;
        let tip = tip_of(&own, folder).await?;
        // The files have all of main already, but the branch doesn't.
        let merged = half.as_ref().filter(|half| !half.is_over);
        let from = match merged {
            Some(half) => Some(half.main.clone()),
            None => parted(&own, main, &tip).await?,
        };
        let nothing = || GitError::Failed("the branch has nothing in common with main".to_string());
        let from = from.ok_or_else(nothing)?;
        let files = self.files_now(&own, folder, half.as_ref(), &Purpose::Look);
        let files = files.await?;
        let own = own.seeing(files.objects);
        let private: HashSet<PathBuf> = files.private.into_iter().map(|(path, _)| path).collect();
        let mut changes = pairs(&own, from.as_str(), files.tree.as_str()).await?;
        changes.retain(|change| {
            let now = change.now.as_ref();
            !now.is_some_and(|now| private.contains(&now.path))
        });
        Ok(ChangesNow {
            from,
            files: files.tree,
            changes,
            left_out: sorted(files.left_out.into_iter().chain(private).collect()),
        })
    }
}
