//! What a repo needs before an agent or its tests can start: copies of files that Git ignores,
//! and a command that installs the rest. Both come from the settings of the user.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::failure::{failed, question};
use super::{GitFolders, tools_of, without_stop};
use crate::agent::{AgentPlace, TestEnd, TestStop};
use crate::config::RepoConfig;
use crate::domain::work::WorkPlace;
use crate::engine::works::{Cut, Failure, Prepared, TestRun};
use crate::git::{AgentGit, GivenFile, Setup, SetupFiles, WorkFolder, WorkFolders, give_copy};

impl GitFolders {
    /// The files first, since the command may need them.
    pub(super) async fn prepare_folder(
        &self,
        work: &WorkPlace,
        stop: CancellationToken,
    ) -> Result<Cut<Prepared>, Failure> {
        let (folders, folder) = self.open(work).await?;
        let (_, repo) = self.linked.settings_of(work).await?;
        let given = folders.give(&folder, &repo.path, &repo.prepare.files);
        given.await.map_err(failed)?;
        let Some(command) = &repo.prepare.setup else {
            return Ok(Cut::Done(Prepared::Nothing));
        };
        // Before anything is noted.
        let tools = tools_of(&repo).await?;
        let temps = self.temps.several().await?;
        let [_, git, temp] = &temps;
        let begun = folders.begin_setup(&folder, command, git).await;
        let ran = match begun.map_err(failed) {
            Ok(Setup::Ready(git)) => {
                let place = place(&folders, &folder, &repo, tools, &git, temp).await;
                self.run_begun(&folders, &folder, &repo, place, stop).await
            }
            Ok(Setup::Already) => Ok(Cut::Done(Prepared::Already)),
            Ok(Setup::LeftOver(files)) => Err(has_changed(&files, &folder)),
            Err(failure) => Err(failure),
        };
        self.temps.delete_all(&temps).await;
        ran
    }

    async fn run_begun(
        &self,
        folders: &WorkFolders,
        folder: &WorkFolder,
        repo: &RepoConfig,
        place: Result<AgentPlace, Failure>,
        stop: CancellationToken,
    ) -> Result<Cut<Prepared>, Failure> {
        let ran = match place {
            Ok(place) => self.run_setup(repo, &place, stop).await,
            Err(failure) => Err(failure),
        };
        let has_worked = matches!(&ran, Ok(Cut::Done(Some(run))) if run.has_passed());
        // Whatever came of it, it can have changed files.
        let changed = folders.end_setup(folder, has_worked).await;
        let run = match ran? {
            Cut::Done(Some(run)) => run,
            Cut::Done(None) => return Ok(Cut::Done(Prepared::Nothing)),
            Cut::Stopped => return Ok(Cut::Stopped),
        };
        if !run.has_passed() {
            return Ok(Cut::Done(Prepared::Failed(run)));
        }
        match changed.map_err(failed)? {
            Some(files) => Err(has_changed(&files, folder)),
            None => Ok(Cut::Done(Prepared::Now(run))),
        }
    }

    /// The same in a copy for one run of the tests. The files come from the user again, since
    /// an agent can have changed those in the work folder.
    pub(super) async fn prepare_copy(
        &self,
        (folders, folder): (&WorkFolders, &WorkFolder),
        repo: &RepoConfig,
        place: &AgentPlace,
        stop: CancellationToken,
    ) -> Result<Cut<Option<TestRun>>, Failure> {
        let names = &repo.prepare.files;
        folders.check_given(folder, names).await.map_err(failed)?;
        let given = give_copy(&place.folder, &repo.path, names).await;
        let others = given.map_err(failed)?.files;
        let others: Vec<GivenFile> = others.into_iter().filter(|file| file.is_other).collect();
        if let Some(other) = others.first() {
            return Err(question(format!(
                "The tests can't have your file {name}, because the branch has one of its own \
                 there. Take that out of the branch, or {name} out of \"copy_files\" in your \
                 settings",
                name = crate::clean::clean(&other.path.to_string_lossy())
            )));
        }
        self.run_setup(repo, place, stop).await
    }

    /// `None` if there is no command.
    async fn run_setup(
        &self,
        repo: &RepoConfig,
        place: &AgentPlace,
        stop: CancellationToken,
    ) -> Result<Cut<Option<TestRun>>, Failure> {
        let Some(command) = &repo.prepare.setup else {
            return Ok(Cut::Done(None));
        };
        let end = self
            .runner
            .run_test(place, command, limit(repo), stop)
            .await;
        let end = end.map_err(|why| Failure {
            why: without_stop(&why),
            again: true,
        })?;
        Ok(ended(command, end, "the setup was")?.map(Some))
    }
}

/// Its own one: to install everything can take longer than the tests may.
pub(super) fn limit(repo: &RepoConfig) -> Duration {
    Duration::from_secs(u64::from(repo.prepare.minutes) * 60)
}

/// Where the command runs, and the tests.
pub(super) async fn place(
    folders: &WorkFolders,
    folder: &WorkFolder,
    repo: &RepoConfig,
    tools: Vec<PathBuf>,
    git: &AgentGit,
    temp: &Path,
) -> Result<AgentPlace, Failure> {
    Ok(AgentPlace {
        network: repo.network.clone(),
        tools,
        variables: variables(folders, folder, repo).await?,
        ..AgentPlace::new(git, temp.to_path_buf())
    })
}

/// The name and the port of the story, which are the same in a terminal of the user.
pub(super) async fn variables(
    folders: &WorkFolders,
    folder: &WorkFolder,
    repo: &RepoConfig,
) -> Result<Vec<(String, String)>, Failure> {
    let taken = repo.network.local_port.into_iter().collect();
    let variables = folders.own_variables(folder, taken).await;
    variables.map_err(failed)
}

/// A run that the user has to see, however it ended.
pub(super) fn ended(command: &str, end: TestEnd, what: &str) -> Result<Cut<TestRun>, Failure> {
    match end.how {
        TestStop::Stopped => Ok(Cut::Stopped),
        TestStop::DiskFull => Err(Failure {
            why: format!("The disk is nearly full, so {what} stopped"),
            again: true,
        }),
        // An agent can have written a loop without an end, and can repair it.
        TestStop::TimeUp | TestStop::Ended => Ok(Cut::Done(TestRun {
            command: command.into(),
            end,
        })),
    }
}

fn has_changed(files: &SetupFiles, folder: &WorkFolder) -> Failure {
    question(format!(
        "The setup changed files that Git sees, so they would get into the pull request: {files}. \
         Use a command that leaves them as they are, such as npm ci, or add them to .gitignore. \
         Then undo these changes in {} and go on",
        folder.path().display()
    ))
}
