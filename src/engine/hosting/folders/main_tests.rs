//! The setup and the tests on the main branch, before any agent has changed something. They run
//! in the same way as for a work, but without a story and without a trace in the work folders.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::beside::Beside;
use super::failure::{failed, question, without_work};
use super::{GitFolders, main_of, sha, tools_of};
use crate::config::{Config, RepoConfig};
use crate::domain::Sha;
use crate::engine::create::on_disk;
use crate::engine::works::{Cut, Failure, TestRun};
use crate::git::{AgentGit, Commit, GitError, WorkFolder, WorkFolders};
use crate::pty::sandbox_works;

/// The start of the branch in the copy, which no remote ever gets. With an end of its own, since
/// anybody can have a branch with this name.
const BRANCH: &str = "cruisectl-check";

pub const NO_COMMAND: &str =
    "Name the command that runs all tests as \"test\" in your settings first, then try again";

/// How the main branch did.
#[derive(Clone)]
pub struct MainRan {
    /// Its newest commit, with which all of this ran.
    pub commit: Sha,
    pub config: Config,
    pub repo: RepoConfig,
    /// How each command ended, and after how long. `None` without a `setup`.
    pub setup: Option<(TestRun, Duration)>,
    /// `None` if the setup failed, since they don't run then.
    pub tests: Option<(TestRun, Duration)>,
}

/// Runs the tests of the main branch.
#[async_trait]
pub trait MainTests: Send + Sync {
    /// Why nothing can run in the sandbox here, for the user. It is tried out.
    async fn sandbox(&self) -> Result<(), String>;

    /// Takes a clean copy of what the main branch has now at the remote, and runs the setup and
    /// the tests of the settings there. Nothing of the copy stays.
    async fn run_main(&self, repo: &str, stop: CancellationToken) -> Result<Cut<MainRan>, Failure>;
}

#[async_trait]
impl MainTests for GitFolders {
    async fn sandbox(&self) -> Result<(), String> {
        on_disk(sandbox_works).await?
    }

    async fn run_main(&self, repo: &str, stop: CancellationToken) -> Result<Cut<MainRan>, Failure> {
        let ran = self.run_once(repo, stop).await;
        // There is only the check.
        ran.map_err(without_work)
    }
}

/// A copy of the main branch in which nothing ran yet.
pub(super) struct MainCopy {
    folders: WorkFolders,
    folder: WorkFolder,
    git: AgentGit,
    commit: Commit,
    config: Config,
    repo: RepoConfig,
}

impl GitFolders {
    async fn run_once(&self, repo: &str, stop: CancellationToken) -> Result<Cut<MainRan>, Failure> {
        let (_, of) = self.linked.settings_for(repo).await?;
        // Both are said before the copy, which can take minutes.
        if of.test.is_none() {
            return Err(question(NO_COMMAND));
        }
        tools_of(&of).await?;
        // As the settings write it, like a work, or it would get a second store.
        let repo = of.github.as_deref().unwrap_or(repo);
        let temps = self.temps.several().await?;
        let made = async {
            let folders = self.linked.newest(repo).await?;
            self.copy_main((&folders, repo), &temps).await
        };
        let made = tokio::select! {
            biased;
            // Git ends once nobody waits for it any more.
            () = stop.cancelled() => None,
            made = made => Some(made),
        };
        let Some(made) = made else {
            self.temps.delete_cut_off(&temps).await;
            return Ok(Cut::Stopped);
        };
        let ran = match made {
            Ok(copy) => self.run_on_main(copy, &temps, stop).await,
            Err(failure) => Err(failure),
        };
        self.temps.delete_all(&temps).await;
        ran
    }

    /// With the newest work folders of the repo.
    pub(super) async fn copy_main(
        &self,
        (folders, repo): (&WorkFolders, &str),
        [apart, copy, git, _]: &[PathBuf; 4],
    ) -> Result<MainCopy, Failure> {
        if !folders.store().has_sandbox() {
            return Err(failed(GitError::NoSandbox));
        }
        let commit = main_of(folders).await?;
        let folders = folders.apart(apart, BRANCH);
        let branch = format!("{BRANCH}-{}", Uuid::new_v4().simple());
        let made = folders.create(&branch, &commit).await.map_err(failed)?;
        let folder = made.folder;
        let copied = folders.copy(&folder, copy, git).await.map_err(failed)?;
        // Only now, as for a work: the user may have changed something meanwhile.
        let (config, repo) = self.linked.settings_for(repo).await?;
        if repo.test.is_none() {
            return Err(question(NO_COMMAND));
        }
        Ok(MainCopy {
            folders,
            folder,
            git: copied.git,
            commit,
            config,
            repo,
        })
    }

    async fn run_on_main(
        &self,
        copy: MainCopy,
        [.., temp]: &[PathBuf; 4],
        stop: CancellationToken,
    ) -> Result<Cut<MainRan>, Failure> {
        let place = (&copy.folders, &copy.folder, &copy.git, &**temp);
        let settings = (&copy.config, &copy.repo);
        let ran = self.run_in_copy(place, settings, stop).await?;
        Ok(ran.map(|ran| MainRan {
            commit: sha(&copy.commit),
            config: copy.config,
            repo: copy.repo,
            setup: ran.setup,
            tests: ran.tests,
        }))
    }
}

#[async_trait]
impl<F: MainTests + super::Folders + 'static> MainTests for Beside<F> {
    async fn sandbox(&self) -> Result<(), String> {
        let tried = self.run(|inner| async move { Ok(inner.sandbox().await) });
        tried.await.map_err(|failure| format!("{}.", failure.why))?
    }

    async fn run_main(&self, repo: &str, stop: CancellationToken) -> Result<Cut<MainRan>, Failure> {
        let repo = repo.to_owned();
        self.run(|inner| async move { inner.run_main(&repo, stop).await })
            .await
    }
}
