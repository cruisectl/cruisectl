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
use crate::git::{AgentGit, GitError, GivenFile, Setup, SetupFiles, WorkFolder, WorkFolders};

/// The command of the settings, with its own time limit: to install everything can take longer
/// than the tests may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SetupCommand<'a> {
    pub text: &'a str,
    pub limit: Duration,
}

pub(super) fn setup_of(repo: &RepoConfig) -> Option<SetupCommand<'_>> {
    let limit = Duration::from_secs(u64::from(repo.prepare.minutes) * 60);
    let text = repo.prepare.setup.as_deref()?;
    Some(SetupCommand { text, limit })
}

impl GitFolders {
    /// The files first, since the command may need them.
    pub(super) async fn prepare_folder(
        &self,
        work: &WorkPlace,
        stop: CancellationToken,
    ) -> Result<Cut<Prepared>, Failure> {
        let (folders, folder) = self.open(work).await?;
        let (_, repo) = self.linked.settings_of(work).await?;
        self.prepare_with((&folders, &folder), &repo, stop).await
    }

    pub(super) async fn prepare_with(
        &self,
        (folders, folder): (&WorkFolders, &WorkFolder),
        repo: &RepoConfig,
        stop: CancellationToken,
    ) -> Result<Cut<Prepared>, Failure> {
        let (command, names) = (setup_of(repo), &repo.prepare.files);
        let has_any = command.is_some() || !names.is_empty();
        if has_any && !folders.store().has_sandbox() {
            return Err(failed(GitError::NoSandbox));
        }
        let given = folders.give(folder, &repo.path, names);
        given.await.map_err(failed)?;
        let Some(command) = command else {
            let left = folders.left_by_setup(folder).await.map_err(failed)?;
            return match left {
                Some(files) => Err(has_changed(&files, folder)),
                None => Ok(Cut::Done(Prepared::Nothing)),
            };
        };
        // Before anything is noted.
        let tools = tools_of(repo).await?;
        let variables = variables(folders, folder, repo).await?;
        let temps = self.temps.several().await?;
        let [_, git, temp] = &temps;
        let begun = folders.begin_setup(folder, command.text, git).await;
        let ran = match begun.map_err(failed) {
            Ok(Setup::Ready(git)) => {
                let place = place(repo, tools, variables, &git, temp);
                self.run_begun((folders, folder), command, &place, stop)
                    .await
            }
            Ok(Setup::Already) => Ok(Cut::Done(Prepared::Already)),
            Ok(Setup::LeftOver(files)) => Err(has_changed(&files, folder)),
            Err(failure) => Err(failure),
        };
        self.temps.delete_all(&temps).await;
        ran
    }

    pub(super) async fn run_begun(
        &self,
        (folders, folder): (&WorkFolders, &WorkFolder),
        command: SetupCommand<'_>,
        place: &AgentPlace,
        stop: CancellationToken,
    ) -> Result<Cut<Prepared>, Failure> {
        // After an error, something of it can still run and change files. So it stays noted as
        // one that was cut off, and the next look finds what it has done.
        let run = self.run_setup(command, place, stop).await?;
        let has_worked = matches!(&run, Cut::Done(run) if run.has_passed());
        // Whatever came of it, it can have changed files.
        let changed = folders.end_setup(folder, has_worked).await;
        let run = match run {
            Cut::Done(run) => run,
            Cut::Stopped => return Ok(Cut::Stopped),
        };
        let left = match changed {
            Ok(files) => files.map(|files| has_changed(&files, folder)),
            Err(why) => Some(failed(why)),
        };
        match left {
            left if !run.has_passed() => Ok(Cut::Done(Prepared::Failed {
                run,
                left: left.map(|failure| failure.why),
            })),
            Some(failure) => Err(failure),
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
        let given = folders.give_copy(folder, &place.folder, &repo.path, names);
        let others = given.await.map_err(failed)?.files;
        let others: Vec<GivenFile> = others.into_iter().filter(|file| file.is_other).collect();
        if let Some(other) = others.first() {
            return Err(question(format!(
                "The tests can't have your file {name}, because the branch has one of its own \
                 there. Take that out of the branch, or {name} out of \"copy_files\" in your \
                 settings",
                name = crate::clean::clean(&other.path.to_string_lossy())
            )));
        }
        match setup_of(repo) {
            Some(command) => Ok(self.run_setup(command, place, stop).await?.map(Some)),
            None => Ok(Cut::Done(None)),
        }
    }

    async fn run_setup(
        &self,
        command: SetupCommand<'_>,
        place: &AgentPlace,
        stop: CancellationToken,
    ) -> Result<Cut<TestRun>, Failure> {
        let SetupCommand { text, limit } = command;
        let end = self.runner.run_test(place, text, limit, stop).await;
        let end = end.map_err(|why| Failure {
            why: without_stop(&why),
            again: true,
        })?;
        let run = ended(text, end, "the setup was")?;
        Ok(run.map(|run| TestRun {
            is_setup: true,
            ..run
        }))
    }
}

/// Where the command runs, and the tests.
pub(super) fn place(
    repo: &RepoConfig,
    tools: Vec<PathBuf>,
    variables: Vec<(String, String)>,
    git: &AgentGit,
    temp: &Path,
) -> AgentPlace {
    AgentPlace {
        network: repo.network.clone(),
        tools,
        variables,
        ..AgentPlace::new(git, temp.to_path_buf())
    }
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
            is_setup: false,
            end,
        })),
    }
}

fn has_changed(files: &SetupFiles, folder: &WorkFolder) -> Failure {
    let folder = folder.path().display();
    question(if files.changed.is_empty() {
        format!("{files}. Then write what is missing in {folder} again, or try again without it")
    } else {
        format!("{files}. Then undo these changes in {folder} and try again")
    })
}
