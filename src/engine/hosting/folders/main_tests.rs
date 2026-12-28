//! The setup and the tests on the main branch, before any agent has changed something. They run
//! in the same way as for a work, but without a story and without a trace in the work folders.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use super::beside::Beside;
use super::failure::{failed, question};
use super::{GitFolders, main_of, sha, tools_of};
use crate::config::{Config, RepoConfig};
use crate::domain::Sha;
use crate::engine::create::on_disk;
use crate::engine::works::{Cut, Failure, TestRun};
use crate::git::{GitError, WorkFolders};
use crate::pty::sandbox_works;

/// The branch in the copy. No remote ever gets it.
const BRANCH: &str = "cruisectl-check";

pub(super) const NO_COMMAND: &str =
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
        let (_, of) = self.linked.settings_for(repo).await?;
        // Both are said before the copy, which can take minutes.
        if of.test.is_none() {
            return Err(question(NO_COMMAND));
        }
        tools_of(&of).await?;
        // As the settings write it, like a work, or it would get a second store.
        let repo = of.github.as_deref().unwrap_or(repo);
        let temps = self.temps.several().await?;
        let ran = async {
            let folders = self.linked.newest(repo).await?;
            self.run_on_main((&folders, repo), &temps, stop).await
        };
        let ran = ran.await;
        self.temps.delete_all(&temps).await;
        ran
    }
}

impl GitFolders {
    /// With the newest work folders of the repo.
    pub(super) async fn run_on_main(
        &self,
        (folders, repo): (&WorkFolders, &str),
        [apart, copy, git, temp]: &[PathBuf; 4],
        stop: CancellationToken,
    ) -> Result<Cut<MainRan>, Failure> {
        if !folders.store().has_sandbox() {
            return Err(failed(GitError::NoSandbox));
        }
        let main = main_of(folders).await?;
        let folders = folders.apart(apart);
        let made = folders.create(BRANCH, &main).await.map_err(failed)?;
        let folder = made.folder;
        let copied = folders.copy(&folder, copy, git).await.map_err(failed)?;
        // Only now, as for a work: the user may have changed something meanwhile.
        let (config, of) = self.linked.settings_for(repo).await?;
        if of.test.is_none() {
            return Err(question(NO_COMMAND));
        }
        let place = (&folders, &folder, &copied.git, &**temp);
        let ran = self.run_in_copy(place, (&config, &of), stop).await?;
        Ok(ran.map(|ran| MainRan {
            commit: sha(&main),
            config,
            repo: of,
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
