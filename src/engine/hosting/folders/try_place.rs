//! Where an agent tries the app: a copy of the pushed commit, with what the tests have too, in
//! which the app has started once.

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use super::failure::{failed, question};
use super::prepare::{SetupCommand, give_to_copy, place, setup_of, variables};
use super::{GitFolders, commit_of, without_stop};
use crate::agent::{AgentPlace, AppLog, AppStart};
use crate::clean::clean;
use crate::config::{AppSettings, RepoConfig};
use crate::domain::Sha;
use crate::domain::work::WorkPlace;
use crate::engine::create::on_disk;
use crate::engine::works::{
    AppPlace, BrokenApp, Cut, Failure, FileStamp, FileStamps, ReadyApp, TestRun, why_app_not_known,
};
use crate::git::{GitError, GivenFile, WorkFolder, WorkFolders};
use crate::secrets::{Hidden, Secret};

/// An agent gets nothing done in less.
const LEAST: Duration = Duration::from_secs(60);
const SETUP_AND_START: &str = "the setup and the start of the app took";
/// In bytes, of each file of the user. Longer ones are data and no settings.
const LONGEST_FILE: u64 = 1024 * 1024;
/// In characters. Shorter values are words like "test", and hiding them would hide the rest of
/// a sentence too.
const SHORTEST_VALUE: usize = 6;

/// A trial that is about to begin.
pub(super) struct Begun<'a> {
    pub folders: &'a WorkFolders,
    pub folder: &'a WorkFolder,
    pub repo: &'a RepoConfig,
    pub app: &'a AppSettings,
    pub since: Instant,
}

impl Begun<'_> {
    fn left(&self) -> Duration {
        self.app.limit.saturating_sub(self.since.elapsed())
    }
}

impl GitFolders {
    pub(super) async fn start_app(
        &self,
        work: &WorkPlace,
        commit: &Sha,
        known_secrets: &[String],
        stop: CancellationToken,
    ) -> Result<Cut<AppPlace>, Failure> {
        let (_, repo) = self.linked.settings_of(work).await?;
        if repo.app.is_none() {
            return Ok(Cut::Done(AppPlace::NoCommand));
        }
        let (folders, folder) = self.open(work).await?;
        // What is missing is said before the copy, which can take minutes.
        if !folders.store().has_sandbox() {
            return Err(failed(GitError::NoSandbox));
        }
        self.tools_for(&repo).await?;
        let commit = commit_of(commit)?;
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
            };
            self.start_in(place, &begun, known_secrets, stop).await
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
        known_secrets: &[String],
        stop: CancellationToken,
    ) -> Result<Cut<AppPlace>, Failure> {
        let (repo, app) = (begun.repo, begun.app);
        if !begun.folders.store().has_sandbox() {
            return Err(failed(GitError::NoSandbox));
        }
        // Nothing else is in there yet.
        let root = place.folder.clone();
        let files = off_thread(move || files_in(&root)).await?;
        let both = (begun.folders, begun.folder);
        let own = give_to_copy(both, repo, &place, "The app").await?;
        if let Some(asks) = asks_about(&own, known_secrets) {
            return Ok(Cut::Done(asks));
        }
        let (root, names) = (place.folder.clone(), own);
        let given = off_thread(move || Ok(values_in(&root, &names))).await?;
        if let Some(setup) = setup_of(repo) {
            let limit = setup.limit.min(begun.left());
            let setup = SetupCommand { limit, ..setup };
            match self.run_setup(setup, &place, stop.clone()).await? {
                Cut::Stopped => return Ok(Cut::Stopped),
                Cut::Done(run) if run.has_passed() => {}
                Cut::Done(run) if begun.left().is_zero() => {
                    return Err(no_time(&format!("\"{}\" took", run.command)));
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
        let broken = |why: String, log: AppLog| {
            let hide = |text: String| given.redact(&text);
            AppPlace::DoesNotStart(BrokenApp {
                command: app.start.clone(),
                why: hide(why),
                output: hide(log.output),
                blocked: log.blocked.into_iter().map(hide).collect(),
            })
        };
        let place = match started {
            AppStart::Stopped => return Ok(Cut::Stopped),
            AppStart::OutOfMemory(full) => return Err(question(why_app_not_known(full))),
            AppStart::Ended { code, log } => {
                let why = match code {
                    Some(code) => format!("It ended by itself with the exit code {code}"),
                    None => "It was ended by a signal".into(),
                };
                return Ok(Cut::Done(broken(why, log)));
            }
            // With more time, it could have been ready.
            AppStart::NotReady { .. } if begun.left() < LEAST => {
                return Err(no_time(SETUP_AND_START));
            }
            AppStart::NotReady { why, log } => return Ok(Cut::Done(broken(why, log))),
            AppStart::Ready { .. } => place,
        };
        let left = begun.left();
        if left < LEAST {
            return Err(no_time(SETUP_AND_START));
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

/// The files whose secrets the user hasn't heard of. An agent can read all that is there, and
/// it can be of another service than the one that builds.
fn asks_about(files: &[GivenFile], known: &[String]) -> Option<AppPlace> {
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
    let why = format!(
        "This may hold secrets by now, so no agent has tried the app: {}. Go on if the agent \
         may read it, or take it out of \"copy_files\" in your settings first",
        named.join(", ")
    );
    Some(AppPlace::AsksFirst { why, new_secrets })
}

/// What the files of the user say, as far as a text could tell it: their lines, and what
/// stands behind a name in them.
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

/// `NAME=value`, `name: value`, `"name": "value",` or a line without a name, as in a key.
pub(super) fn values_of(line: &str) -> Vec<Secret> {
    let line = line.trim();
    if line.starts_with('#') || line.starts_with("//") {
        return Vec::new();
    }
    let bare = |text: &str| {
        let text = text.trim().trim_end_matches([',', ';']);
        text.trim_matches(['"', '\'', '`']).trim().to_owned()
    };
    let is_name = |name: &str| {
        let name = name.trim().trim_start_matches("export ");
        let name = name.trim_matches(['"', '\'']);
        let is_plain = |sign: char| sign.is_alphanumeric() || "_-.".contains(sign);
        !name.is_empty() && name.chars().all(is_plain)
    };
    let named = line.split_once(['=', ':']);
    let value = named.filter(|(name, _)| is_name(name));
    let value = bare(value.map_or(line, |(_, value)| value));
    // In an address, only what stands before the host is a login.
    let address = value.split_once("://").map(|(_, rest)| {
        let host = rest.split(['/', '?']).next().unwrap_or_default();
        let login = host.rsplit_once('@').map(|(login, _)| login);
        login.map(|login| {
            login
                .split_once(':')
                .map_or(login, |(_, word)| word)
                .to_owned()
        })
    });
    let value = match address {
        Some(login) => login.unwrap_or_default(),
        None => value,
    };
    let is_secret = value.chars().count() >= SHORTEST_VALUE && !is_harmless(&value);
    is_secret.then(|| Secret::new(&value)).into_iter().collect()
}

/// Without these, no step could say which page it is about.
fn is_harmless(value: &str) -> bool {
    let is_place = value.starts_with(['/', '.']) || value.starts_with("localhost");
    let is_number = value
        .chars()
        .all(|sign| sign.is_ascii_digit() || sign == '.');
    let is_word = value.chars().all(|sign| sign.is_ascii_lowercase());
    is_place || is_number || is_word
}

fn hidden(run: TestRun, given: &Hidden) -> TestRun {
    let mut run = run;
    run.end.output = given.redact(&run.end.output);
    run
}

fn no_time(what: &str) -> Failure {
    question(format!(
        "There was no time left for an agent to try the app: {what} too long. Raise \
         \"try_minutes\" in your settings"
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
) -> Result<Vec<String>, Failure> {
    let root = place.folder.clone();
    let now = off_thread({
        let paths = before.keys().cloned().collect();
        move || Ok(stamps(&root, paths))
    });
    let now = now.await?;
    let changed = before
        .iter()
        .filter(|(path, stamp)| now.get(*path) != Some(stamp));
    let names = changed.map(|(path, _)| clean(&path.to_string_lossy()));
    Ok(names.collect())
}
