//! Where an agent tries the app: a copy of the pushed commit, with what the tests have too, in
//! which the app has started once.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::failure::{failed, question};
use super::given_values::values_of;
use super::prepare::{SetupCommand, give_to_copy, place, setup_of, variables};
use super::{GitFolders, commit_of, without_stop};
use crate::agent::{AgentPlace, AppLog, AppStart};
use crate::clean::clean;
use crate::config::{AppSettings, PORT_OF_STORY, RepoConfig};
use crate::domain::work::WorkPlace;
use crate::engine::create::on_disk;
use crate::engine::works::{
    AppFault, AppPlace, BrokenApp, ChangedFiles, Cut, Failure, FileStamp, FileStamps, ReadyApp,
    TestRun, TrialRequest, why_app_not_known,
};
use crate::git::{GitError, GivenFile, WorkFolder, WorkFolders};
use crate::secrets::Hidden;

/// An agent gets nothing done in less.
const LEAST: Duration = Duration::from_secs(60);
const SETUP_AND_START: &str = "the setup and the start of the app took";
/// In bytes, of each file of the user. Longer ones are data and no settings.
const LONGEST_FILE: u64 = 1024 * 1024;
/// Of files that somebody has changed. The others are only counted.
const MOST_NAMES: usize = 20;

/// A trial that is about to begin.
pub(super) struct Begun<'a> {
    pub folders: &'a WorkFolders,
    pub folder: &'a WorkFolder,
    pub repo: &'a RepoConfig,
    pub app: &'a AppSettings,
    pub since: Instant,
    /// What the story has left for all of it.
    pub most: Duration,
}

impl Begun<'_> {
    fn left(&self) -> Duration {
        let limit = self.app.limit.min(self.most);
        limit.saturating_sub(self.since.elapsed())
    }

    /// `what` took too long, such as "the setup took".
    fn no_time(&self, what: &str) -> Failure {
        if self.most < self.app.limit {
            return no_time_of_story(what);
        }
        question(format!(
            "There was no time left for an agent to try the app: {what} too long. Raise \
             \"try_minutes\" in your settings"
        ))
    }
}

impl GitFolders {
    pub(super) async fn start_app(
        &self,
        work: &WorkPlace,
        request: &TrialRequest,
        stop: CancellationToken,
    ) -> Result<Cut<AppPlace>, Failure> {
        let called = Instant::now();
        let (_, repo) = self.linked.settings_of(work).await?;
        if repo.app.is_none() {
            return Ok(Cut::Done(AppPlace::NoCommand));
        }
        if request.most < LEAST {
            return Err(no_time_of_story("the steps before took"));
        }
        let (folders, folder) = self.open(work).await?;
        // What is missing is said before the copy, which can take minutes.
        if !folders.store().has_sandbox() {
            return Err(failed(GitError::NoSandbox));
        }
        self.tools_for(&repo).await?;
        let commit = commit_of(&request.commit)?;
        let temps = self.temps.several().await?;
        let [copy, git, temp] = &temps;
        let started = async {
            let copied = folders.copy_commit(&folder, &commit, copy, git).await;
            let copied = copied.map_err(failed)?;
            // Only now: the copy can take minutes, and the user may change something meanwhile.
            let (_, repo) = self.linked.settings_of(work).await?;
            let Some(app) = &repo.app else {
                return Ok(Cut::Done(AppPlace::NoCommand));
            };
            let tools = self.tools_for(&repo).await?;
            let variables = variables(&folders, &folder, &repo).await?;
            let place = AgentPlace {
                is_copy: true,
                ..place(&repo, tools, variables, &copied.git, temp)
            };
            let begun = Begun {
                folders: &folders,
                folder: &folder,
                repo: &repo,
                app,
                since: Instant::now(),
                most: request.most.saturating_sub(called.elapsed()),
            };
            self.start_in(place, &begun, request, stop).await
        };
        let started = started.await;
        if !matches!(started, Ok(Cut::Done(AppPlace::Ready(_)))) {
            self.temps.delete_all(&temps).await;
        }
        started
    }

    pub(super) async fn start_in(
        &self,
        place: AgentPlace,
        begun: &Begun<'_>,
        request: &TrialRequest,
        stop: CancellationToken,
    ) -> Result<Cut<AppPlace>, Failure> {
        let (repo, app) = (begun.repo, begun.app);
        if !begun.folders.store().has_sandbox() {
            return Err(failed(GitError::NoSandbox));
        }
        // Nothing else is in there yet.
        let root = place.folder.clone();
        let mut files = off_thread(move || files_in(&root)).await?;
        let both = (begun.folders, begun.folder);
        let own = give_to_copy(both, repo, &place, "The app").await?;
        if let Some(asks) = asks_about(&own, request) {
            return Ok(Cut::Done(asks));
        }
        files.extend(own.iter().map(|file| file.path.clone()));
        let (root, names) = (place.folder.clone(), own);
        let given = off_thread(move || Ok(values_in(&root, &names))).await?;
        if let Some(setup) = setup_of(repo) {
            let limit = setup.limit.min(begun.left());
            let setup = SetupCommand { limit, ..setup };
            match self.run_setup(setup, &place, stop.clone()).await? {
                Cut::Stopped => return Ok(Cut::Stopped),
                Cut::Done(run) if run.has_passed() => {}
                Cut::Done(run) if begun.left().is_zero() => {
                    return Err(begun.no_time(&format!("\"{}\" took", run.command)));
                }
                Cut::Done(run) => return Ok(Cut::Done(AppPlace::NotSetUp(hidden(run, &given)))),
            }
        }
        // The script gives the app a quarter.
        let of_start = AppSettings {
            limit: app.limit.min(begun.left().saturating_mul(4)),
            ..app.clone()
        };
        let started = self.runner.try_start(&place, &of_start, stop).await;
        let started = started.map_err(|why| Failure {
            why: without_stop(&given.redact(&why)),
            again: true,
        })?;
        let broken = |fault: AppFault, log: AppLog| {
            AppPlace::DoesNotStart(broken_app(app.start.clone(), (fault, log), &given))
        };
        let place = match started {
            AppStart::Stopped => return Ok(Cut::Stopped),
            AppStart::OutOfMemory(full) => return Err(question(why_app_not_known(full))),
            AppStart::Ended { code, log } => {
                return Ok(Cut::Done(broken(AppFault::Ended(code), log)));
            }
            // With more time, it could have been ready.
            AppStart::NotReady { .. } if begun.left() < LEAST => {
                return Err(begun.no_time(SETUP_AND_START));
            }
            AppStart::NotReady { why, log } => {
                let fault = AppFault::NotReady {
                    address: address_in_settings(app),
                    seconds: (of_start.limit / 4).as_secs(),
                    why,
                };
                return Ok(Cut::Done(broken(fault, log)));
            }
            AppStart::Ready { .. } => place,
        };
        let left = begun.left();
        if left < LEAST {
            return Err(begun.no_time(SETUP_AND_START));
        }
        let root = place.folder.clone();
        let files = off_thread(move || Ok(stamps(&root, files))).await?;
        Ok(Cut::Done(AppPlace::Ready(Box::new(ReadyApp {
            place,
            app: app.clone(),
            left,
            given,
            files,
        }))))
    }
}

/// Without what the files of the user say. The app has read them, and can write that anywhere.
pub(super) fn broken_app(
    command: String,
    (fault, log): (AppFault, AppLog),
    given: &Hidden,
) -> BrokenApp {
    let hide = |text: String| given.redact(&text);
    BrokenApp {
        command,
        fault: match fault {
            AppFault::NotReady {
                address,
                seconds,
                why,
            } => AppFault::NotReady {
                address,
                seconds,
                why: hide(why),
            },
            ended @ AppFault::Ended(_) => ended,
        },
        output: hide(log.output),
        blocked: log.blocked.into_iter().map(hide).collect(),
    }
}

/// The port of a story is another one each time, so it stays the variable.
pub(super) fn address_in_settings(app: &AppSettings) -> String {
    let Some(ready) = &app.ready else {
        return "The app".into();
    };
    let port = ready.port.map(|port| port.to_string());
    let port = port.unwrap_or_else(|| format!("${PORT_OF_STORY}"));
    format!("http://localhost:{port}{}", ready.path)
}

/// The files whose secrets the user hasn't heard of. An agent can read all that is there, and
/// it can be of another service than the one that builds.
pub(super) fn asks_about(files: &[GivenFile], request: &TrialRequest) -> Option<AppPlace> {
    let known = &request.known_secrets;
    let is_known = |file: &&GivenFile| known.iter().any(|name| Path::new(name) == file.path);
    let files = files.iter().filter(|file| file.may_be_secret);
    let unheard = files.filter(|file| !is_known(file));
    let new_secrets: Vec<String> = unheard
        .map(|file| file.path.to_string_lossy().into_owned())
        .collect();
    if new_secrets.is_empty() {
        return None;
    }
    let named: Vec<String> = new_secrets.iter().map(|path| clean(path)).collect();
    let by = clean(&request.by);
    let why = format!(
        "{by} would try the app next, and could read this, which may hold secrets: {}. Go on if \
         it may, or take it out of \"copy_files\" in your settings first",
        named.join(", ")
    );
    Some(AppPlace::AsksFirst { why, new_secrets })
}

/// What the files of the user say, as far as a text could tell it.
fn values_in(root: &Path, files: &[GivenFile]) -> Hidden {
    let hidden = Hidden::default();
    for file in files {
        let path = root.join(&file.path);
        let is_short = fs::symlink_metadata(&path)
            .is_ok_and(|file| file.is_file() && file.len() <= LONGEST_FILE);
        let text = is_short.then(|| fs::read(&path).ok()).flatten();
        let text = text.unwrap_or_default();
        let values = String::from_utf8_lossy(&text);
        hidden.add(values.lines().flat_map(values_of).collect());
    }
    hidden
}

fn hidden(run: TestRun, given: &Hidden) -> TestRun {
    let mut run = run;
    run.end.output = given.redact(&run.end.output);
    run
}

fn no_time_of_story(what: &str) -> Failure {
    question(format!(
        "There was no time left for an agent to try the app: {what} too long. Allow more time \
         under [loop] in your settings"
    ))
}

async fn off_thread<T: Send + 'static>(
    look: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, Failure> {
    let again = |why: String| Failure {
        why: without_stop(&why),
        again: true,
    };
    let looked = on_disk(look).await.map_err(again)?;
    looked.map_err(|error| again(format!("The copy for the app can't be read: {error}")))
}

/// All files below this folder, but not what a link leads to.
fn files_in(root: &Path) -> io::Result<Vec<PathBuf>> {
    let (mut files, mut folders) = (Vec::new(), vec![root.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                folders.push(path);
            } else if let Ok(path) = path.strip_prefix(root) {
                files.push(path.to_path_buf());
            }
        }
    }
    Ok(files)
}

/// `None` for one that isn't there or that nobody can look at.
fn stamps(root: &Path, files: Vec<PathBuf>) -> FileStamps {
    let stamp = |path: &PathBuf| {
        let found = fs::symlink_metadata(root.join(path)).ok()?;
        Some(FileStamp {
            size: found.len(),
            changed: (found.ctime(), found.ctime_nsec()),
            inode: found.ino(),
        })
    };
    let files = files.into_iter().map(|path| (stamp(&path), path));
    files.map(|(stamp, path)| (path, stamp)).collect()
}

/// Those that somebody has written to since.
pub(super) async fn changed_since(
    place: &AgentPlace,
    before: &FileStamps,
) -> Result<ChangedFiles, Failure> {
    let root = place.folder.clone();
    let now = off_thread({
        let paths = before.keys().cloned().collect();
        move || Ok(stamps(&root, paths))
    });
    let now = now.await?;
    let changed = before
        .iter()
        .filter(|(path, stamp)| now.get(*path) != Some(stamp));
    let names = changed.clone().take(MOST_NAMES);
    Ok(ChangedFiles {
        names: names
            .map(|(path, _)| clean(&path.to_string_lossy()))
            .collect(),
        more: changed.count().saturating_sub(MOST_NAMES),
    })
}
