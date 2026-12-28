//! Keeps the commits of an agent whose work folder is gone.

use std::path::{Path, PathBuf};

use super::agent::mark_unattended;
use super::create::Created;
use super::error::{GitError, Taken};
use super::leads::check_leads;
use super::lost::{LostCommit, everything, heads, lines, lost_commits};
use super::remove::{Forgotten, Kept, repos_of_agent};
use super::repo::Commit;
use super::sizes::{Limits, check_sizes};
use super::staged::{LeftBehind, StagedFile};
use super::stand_in::StandIn;
use super::transfer::{pack, receive};
use super::trash::{TrashList, Trashed};
use super::work_folder::WorkFolders;

/// The newest commits that were kept, each under its ID.
pub(super) const KEPT: &str = "refs/agent/kept/";

/// A new work folder, and the commits of an agent from before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rescued {
    pub created: Created,
    /// No branch has them. `git log --glob=refs/agent/kept` shows them in the
    /// work folder.
    pub commits: Vec<LostCommit>,
    /// Not in the work folder, only in the old Git folder of the agent.
    pub staged: Vec<StagedFile>,
    /// Submodules and further worktrees that the agent has made. They can have
    /// commits of their own, and are in the same place.
    pub repos: Vec<PathBuf>,
}

impl WorkFolders {
    /// For a story whose work folder is gone, although an agent had commits in one of
    /// [`WorkFolders::old_agents`] or [`TrashList::left_by_agents`]. The new work folder starts
    /// at the branch of the remote, or else at `base`. The commits are kept in it, but not on
    /// the branch. The Git folder of the agent is an old one then, and so is the one of a later
    /// agent. `None` if the agent has no commits that the remote lacks: then nothing changes.
    pub async fn rescue(&self, old: &Trashed, base: &Commit) -> Result<Option<Rescued>, GitError> {
        self.check_name(&old.branch)?;
        let _lock = self.lock(&old.branch).await?;
        self.check_old(old, &["git/old", "agents"])?;
        let folder = self.folder_of(&old.branch);
        if self.is_there(&folder).await? {
            return Err(Taken::WorkFolder(folder).into());
        }
        let tip = self.store.tip(&old.branch).await?.unwrap_or(base.clone());
        if !self.store.contains(&tip).await? {
            return Err(GitError::NoCommit(tip.to_string()));
        }
        let repos = repos_of_agent(&old.path).await?;
        let left = self.only_in_agent(&old.path, None).await?;
        if left.commits.is_empty() {
            return Ok(None);
        }
        let (temp, created) = self.write_folder(folder, &tip).await?;
        self.keep_commits(&old.path, &left.commits, &temp.path)
            .await?;
        self.put_in_place(&temp, &created).await?;
        Ok(Some(Rescued {
            created,
            commits: left.commits,
            staged: left.staged,
            repos: repos.iter().map(|repo| inside(repo, &old.path)).collect(),
        }))
    }

    /// Fails if it is no folder in one of these places.
    fn check_old(&self, old: &Trashed, places: &[&str]) -> Result<(), GitError> {
        let is_there = old.path.symlink_metadata();
        let is_place = |kind: &&str| old.path.parent() == Some(&self.place(kind));
        if !places.iter().any(is_place) || is_there.is_err() {
            return Err(GitError::Missing(old.path.clone()));
        }
        if is_there.is_ok_and(|entry| entry.is_dir()) {
            return Ok(());
        }
        Err(GitError::Changed(old.path.clone()))
    }

    /// What the agent has committed or staged and the remote doesn't have. Files that are just
    /// so in the work folder, if there is one, are not named. Fails if Git can't read all that
    /// leads to commits.
    pub(super) async fn only_in_agent(
        &self,
        git: &Path,
        own: Option<&StandIn<'_>>,
    ) -> Result<LeftBehind, GitError> {
        let agent = StandIn::of_agent(&self.store, git).await?;
        let more = check_leads(&agent).await?;
        let known = self.store.without_known().await?;
        Ok(LeftBehind {
            commits: lost_commits(&agent, &everything(&more), &known, None).await?,
            staged: self.only_staged(&agent, own).await?,
        })
    }

    /// Whether the Git folder of an agent has anything that the remote lacks.
    pub(super) async fn has_agent_work(&self, git: &Path) -> Result<bool, GitError> {
        let repos = repos_of_agent(git).await?;
        Ok(!repos.is_empty() || !self.only_in_agent(git, None).await?.is_empty())
    }

    /// Copies them from the Git folder of the agent to the clone in `folder`.
    async fn keep_commits(
        &self,
        git: &Path,
        commits: &[LostCommit],
        folder: &Path,
    ) -> Result<(), GitError> {
        if commits.is_empty() {
            return Ok(());
        }
        let agent = StandIn::of_agent(&self.store, git).await?;
        let known = self.store.without_known().await?;
        let heads = heads(&agent, &known, &check_leads(&agent).await?).await?;
        let wanted = lines(&heads) + &known;
        check_sizes(&agent, &wanted, Limits::default()).await?;
        let packed = pack(&agent, &wanted, None).await?;
        let own = StandIn::of_folder(&self.store, folder).await?;
        receive(&self.store, &own, &packed, &heads, &known).await?;
        for head in &heads {
            let name = format!("{KEPT}{head}");
            let words = ["update-ref", "--no-deref", &name, head.as_str()];
            own.ask(&own.call(words)).await?;
        }
        Ok(())
    }

    /// The Git folders of agents that were taken away, the newest first. One
    /// with commits or staged files that the remote lacks stays until those are
    /// there, or until [`WorkFolders::delete_old_agent`].
    pub async fn old_agents(&self) -> Result<TrashList, GitError> {
        self.all_in("git/old").await
    }

    /// Puts such a folder back, so that it can be imported. The one that is
    /// there now takes its place among the old ones.
    pub async fn restore_agent(&self, old: &Trashed) -> Result<(), GitError> {
        let _lock = self.lock(&old.branch).await?;
        self.check_old(old, &["git/old"])?;
        let folder = self.folder_of(&old.branch);
        // The work folder can have come back with one.
        self.take_out(&folder).await?;
        self.replace_agent(&old.branch, &old.path, &self.agent_of(&old.branch))
            .await?;
        // The user wants its commits, whoever made them.
        let data = folder.data();
        if data.exists() {
            mark_unattended(&data, false).await?;
        }
        Ok(())
    }

    /// Deletes such a folder at once. If it has anything that the remote lacks,
    /// it is [`Kept::Forgotten`], and the user has to agree to all IDs in there.
    pub async fn delete_old_agent(&self, old: &Trashed, agreed: &[Commit]) -> Result<(), Kept> {
        let _lock = self.lock(&old.branch).await?;
        self.check_old(old, &["git/old"])?;
        let repos = repos_of_agent(&old.path).await?;
        if !repos.is_empty() {
            return Err(Kept::Repos(repos));
        }
        let agent = self.only_in_agent(&old.path, None).await?;
        if agent.ids().any(|id| !agreed.contains(id)) {
            let own = Vec::new();
            return Err(Kept::Forgotten(Forgotten { own, agent }));
        }
        Ok(self.delete_soon(&old.path).await?)
    }
}

/// Without the place where the Git folder is only for now.
fn inside(repo: &Path, git: &Path) -> PathBuf {
    repo.strip_prefix(git).unwrap_or(repo).to_path_buf()
}
