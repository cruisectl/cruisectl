//! What a repo needs before an agent or its tests can start: copies of files that Git ignores,
//! and a command that installs the rest. Both come from the settings of the user.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::failure::{failed, question};
use super::live::{AgreedSetup, NotReady, names};
use super::{GitFolders, without_stop};
use crate::agent::{AgentPlace, TestEnd, TestStop};
use crate::clean::clean;
use crate::config::{Prepare, RepoConfig};
use crate::domain::work::WorkPlace;
use crate::engine::works::{Cut, Failure, Prepared, Readied, TestRun};
use crate::git::{
    AgentGit, GitError, Given, GivenFile, Had, Harmless, Setup, SetupFiles, WorkFolder, WorkFolders,
};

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

/// After a setup that worked otherwise.
const HAS_UNDONE: &str =
    "No agent has started there. Write them again first, or try again without them";

impl GitFolders {
    /// The files first, since the command may need them.
    pub(super) async fn prepare_folder(
        &self,
        work: &WorkPlace,
        known_secrets: &[String],
        stop: CancellationToken,
    ) -> Result<Readied, Failure> {
        let (folders, folder) = self.open(work).await?;
        let (_, repo) = self.linked.settings_of(work).await?;
        let harmless = Harmless::AllBut(known_secrets.to_vec());
        let given = match give((&folders, &folder), &repo, &harmless).await {
            Err(GitError::NewSecret(files)) => return Ok(asks_about(&files)),
            given => given.map_err(failed)?,
        };
        Ok(self.set_up((&folders, &folder), &repo, &given, stop).await)
    }

    /// The same, but only what the user has agreed to. The settings can have changed since, and
    /// what is in the files too.
    pub(super) async fn prepare_agreed(
        &self,
        work: &WorkPlace,
        agreed: &AgreedSetup,
        stop: CancellationToken,
    ) -> Result<Readied, NotReady> {
        let (folders, folder) = self.open(work).await?;
        let (_, repo) = self.linked.settings_of(work).await?;
        if repo.prepare != agreed.prepare {
            return Err(NotReady::OtherSettings);
        }
        let given = match give((&folders, &folder), &repo, &agreed.harmless).await {
            Err(GitError::NewSecret(files)) => {
                return Err(NotReady::MayBeSecret(names(folder.path(), &files)));
            }
            given => given.map_err(failed)?,
        };
        Ok(self.set_up((&folders, &folder), &repo, &given, stop).await)
    }

    /// Whether an agent can go on in this folder without a word about its setup.
    pub(super) async fn had_before(
        &self,
        work: &WorkPlace,
        prepare: &Prepare,
    ) -> Result<Had, Failure> {
        let (folders, folder) = self.open(work).await?;
        let (_, repo) = self.linked.settings_of(work).await?;
        let command = prepare.setup.as_deref();
        let had = folders.has_had(&folder, &repo.path, command, &prepare.files);
        had.await.map_err(failed)
    }

    /// After [`give`].
    async fn set_up(
        &self,
        (folders, folder): (&WorkFolders, &WorkFolder),
        repo: &RepoConfig,
        given: &Given,
        stop: CancellationToken,
    ) -> Readied {
        let mut how = self.set_up_in((folders, folder), repo, stop).await;
        let lost = match folders.lost_by_setup(folder).await {
            Ok(files) => lost_in(&files, folder),
            Err(why) => {
                let is_fine = matches!(
                    &how,
                    Ok(Cut::Done(
                        Prepared::Nothing | Prepared::Already | Prepared::Now(_)
                    ))
                );
                if is_fine {
                    how = Err(failed(why));
                }
                None
            }
        };
        let notes = about(given, folder);
        Readied {
            how,
            lost,
            notes,
            new_secrets: Vec::new(),
        }
    }

    async fn set_up_in(
        &self,
        (folders, folder): (&WorkFolders, &WorkFolder),
        repo: &RepoConfig,
        stop: CancellationToken,
    ) -> Result<Cut<Prepared>, Failure> {
        let Some(command) = setup_of(repo) else {
            let left = folders.left_by_setup(folder).await.map_err(failed)?;
            return match left {
                Some(files) => Err(self.has_changed(&files, folder)),
                None => Ok(Cut::Done(Prepared::Nothing)),
            };
        };
        // Before anything is noted.
        let tools = self.tools_for(repo).await?;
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
            Ok(Setup::LeftOver(files)) => Err(self.has_changed(&files, folder)),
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
            Ok(None) => None,
            Ok(Some(files)) if !files.changed.is_empty() => Some(self.has_changed(&files, folder)),
            // What is lost is said besides.
            Ok(Some(_)) if !run.has_passed() => None,
            Ok(Some(_)) => Some(question(HAS_UNDONE)),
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

    fn has_changed(&self, files: &SetupFiles, folder: &WorkFolder) -> Failure {
        if self.linked.is_of_fix() {
            // Its folder goes, and the next one is new.
            return question(format!("{files}. Then try again"));
        }
        let folder = folder.path().display();
        question(format!(
            "{files}. Then undo these changes in {folder} and try again"
        ))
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
        give_to_copy((folders, folder), repo, place, "The tests").await?;
        match setup_of(repo) {
            Some(command) => Ok(self.run_setup(command, place, stop).await?.map(Some)),
            None => Ok(Cut::Done(None)),
        }
    }

    pub(super) async fn run_setup(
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

/// The files of the user that the settings name, for `who` runs in this copy.
pub(super) async fn give_to_copy(
    (folders, folder): (&WorkFolders, &WorkFolder),
    repo: &RepoConfig,
    place: &AgentPlace,
    who: &str,
) -> Result<Vec<GivenFile>, Failure> {
    let names = &repo.prepare.files;
    let given = folders.give_copy(folder, &place.folder, &repo.path, names);
    let files = given.await.map_err(failed)?.files;
    if let Some(other) = files.iter().find(|file| file.is_other) {
        return Err(question(format!(
            "{who} can't have your file {name}, because the branch has one of its own \
             there. Take that out of the branch, or {name} out of \"copy_files\" in your \
             settings",
            name = clean(&other.path.to_string_lossy())
        )));
    }
    Ok(files)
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
        most_memory: most_memory(repo),
        network: repo.network.clone(),
        tools,
        variables,
        ..AgentPlace::new(git, temp.to_path_buf())
    }
}

/// In bytes.
pub(super) fn most_memory(repo: &RepoConfig) -> Option<u64> {
    Some(u64::from(repo.memory_gb?) * 1024 * 1024 * 1024)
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
        // Whoever asks the user shows what it wrote until then.
        TestStop::TimeUp | TestStop::Ended | TestStop::OutOfMemory(_) => Ok(Cut::Done(TestRun {
            command: command.into(),
            is_setup: false,
            end,
        })),
    }
}

/// These may hold secrets, and nobody has told the user.
fn asks_about(files: &[PathBuf]) -> Readied {
    // All of them, since the yes counts for all. The user has written them.
    let files = files.iter().filter_map(|path| path.to_str());
    let new_secrets: Vec<String> = files.map(String::from).collect();
    let named: Vec<String> = new_secrets.iter().map(|path| clean(path)).collect();
    let why = format!(
        "This may hold secrets by now, so nothing was copied: {}. Go on if the agent may read \
         it, or take it out of \"copy_files\" in your settings first",
        named.join(", ")
    );
    Readied {
        how: Err(question(why)),
        lost: None,
        notes: Vec::new(),
        new_secrets,
    }
}

/// The files that the settings name, for the work folder.
pub(super) async fn give(
    (folders, folder): (&WorkFolders, &WorkFolder),
    repo: &RepoConfig,
    harmless: &Harmless,
) -> Result<Given, GitError> {
    let Prepare { setup, files, .. } = &repo.prepare;
    let has_any = setup.is_some() || !files.is_empty();
    if has_any && !folders.store().has_sandbox() {
        return Err(GitError::NoSandbox);
    }
    let given = folders.give_known(folder, &repo.path, files, harmless);
    given.await
}

fn of(file: &GivenFile) -> PathBuf {
    file.path.clone()
}

/// Somebody else can have undone them after a setup that was cut off. So it doesn't say who it
/// was.
fn lost_in(files: &[PathBuf], folder: &WorkFolder) -> Option<String> {
    (!files.is_empty()).then(|| {
        format!(
            "Since the setup ran, all changes in {} are gone. Write them again in {} if you need \
             them, and use a command that leaves such files as they are, such as npm ci.",
            names(folder.path(), files),
            folder.path().display()
        )
    })
}

/// Where the agent has something else than the user would think.
fn about(given: &Given, folder: &WorkFolder) -> Vec<String> {
    let others = given.files.iter().filter(|file| file.is_other);
    let others: Vec<PathBuf> = others.map(of).collect();
    let others = (!others.is_empty()).then(|| {
        format!(
            "Not copied, because the work folder has another file there: {}. Move that one \
             away to have yours copied the next time.",
            names(folder.path(), &others)
        )
    });
    let left = (!given.left.is_empty()).then(|| {
        format!(
            "Your settings don't name it any more, but a copy is still in the work folder: {}. It \
             was changed, or yours is gone. The agent can read it, so delete it there if it \
             shouldn't.",
            names(folder.path(), &given.left)
        )
    });
    others.into_iter().chain(left).collect()
}
