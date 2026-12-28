//! The home of an agent of Gemini CLI: its key, our settings and nothing of the user's.
//!
//! All of them are files that the agent can't change. The rest is new for each start and gone
//! at the end, so nothing that one agent sets up counts for the next.

use std::io;
use std::path::{Path, PathBuf};

use super::key;
use super::settings::{self, RULES};
use crate::agent::copy::{delete, digest};
use crate::agent::home::{Folders, HomeError, LOGIN, make_file, prepare};
use crate::agent::leak::{self, LoginValues};
use crate::agent::{plain, steps};
use crate::ai::Program;
use crate::files;
use crate::paths::create_private_dir;
use crate::pty::{AgentHome, HomeLock};

const SERVICE: &str = "Google";
/// Gemini CLI has all but its key in this folder of its home.
const OWN: &str = ".gemini";
const SETTINGS: &str = "settings.json";
const TRUST: &str = "trustedFolders.json";
/// In a folder without trust, it only reads this one beside its folder.
const KEY: &str = ".env";
/// The settings for a question, as they are called in the folder of the step.
const FOR_QUESTION: &str = "question.json";

/// The folder of one agent. As long as somebody has its lock, nobody else touches it.
pub(super) struct StepHome {
    folders: Folders,
    folder: PathBuf,
    _lock: HomeLock,
    /// What tells the key from another one.
    used: String,
}

impl StepHome {
    /// Nothing of the agent may run any more. Says whether the user has given another key
    /// meanwhile, so that one that didn't work was only an old one.
    pub fn close(self) -> bool {
        delete(&self.folder);
        let login = plain::read(&self.folders.login.join(LOGIN));
        let now = login.ok().and_then(|login| key::find(&login));
        now.is_some_and(|key| digest(key.as_bytes()) != self.used)
    }
}

/// Prepares a home for an agent that works in `folder`. This reads and writes files, and it
/// can wait a moment for another one. The values are those that no result may hold.
pub(super) fn open(
    data_dir: &Path,
    folder: &str,
) -> Result<(AgentHome, StepHome, LoginValues), HomeError> {
    let folders = prepare(data_dir, Program::Gemini)?;
    let all = folders.lock()?;
    steps::tidy(&folders)?;
    take_new_login(&folders)?;
    let login = plain::read(&folders.login.join(LOGIN));
    let login = login.map_err(|_| HomeError::NoLogin)?;
    let key = key::find(&login).ok_or(HomeError::NoKey(SERVICE))?;
    // One that doesn't look like a key could not be found in a result later.
    let values = leak::one(&key).ok_or(HomeError::NoKey(SERVICE))?;
    let (of_step, lock) = steps::begin(&folders)?;
    drop(all);
    let step = StepHome {
        folders,
        folder: of_step,
        _lock: lock.clone(),
        used: digest(key.as_bytes()),
    };
    match fill(&step.folder, &key, folder, lock) {
        Ok(home) => Ok((home, step, values)),
        Err(error) => {
            step.close();
            Err(error.into())
        }
    }
}

fn fill(step: &Path, key: &str, folder: &str, lock: HomeLock) -> io::Result<AgentHome> {
    for (name, text) in [
        (SETTINGS, settings::ours().to_string()),
        (FOR_QUESTION, settings::for_question().to_string()),
        (TRUST, settings::trust(folder).to_string()),
        (RULES, settings::rules()),
        (KEY, key::file_with(key)),
    ] {
        files::create(&step.join(name), &text)?;
    }
    home_in(step, steps::HOME, SETTINGS, lock)
}

/// Another home of the same agent, only for questions before it starts. For some of them,
/// Gemini CLI trusts the folder, so the repo could leave something there.
pub(super) fn for_question(home: &AgentHome) -> io::Result<AgentHome> {
    let step = home.folder.ancestors().nth(2);
    let (step, lock) = step.zip(home.lock.clone()).ok_or(io::ErrorKind::NotFound)?;
    home_in(step, "question", FOR_QUESTION, lock)
}

/// The home with this name, in which the files of the step are shown.
fn home_in(step: &Path, name: &str, settings: &str, lock: HomeLock) -> io::Result<AgentHome> {
    let home = step.join(name);
    let own = home.join(OWN);
    create_private_dir(&own)?;
    let fixed = [(SETTINGS, settings), (TRUST, TRUST), (RULES, RULES)];
    for (place, _) in fixed {
        make_file(&own.join(place))?;
    }
    Ok(AgentHome {
        fixed: fixed.map(|(place, file)| (place, step.join(file))).into(),
        elsewhere: vec![(home.join(KEY), step.join(KEY))],
        variables: Vec::new(),
        lock: Some(lock),
        ..AgentHome::new(own)
    })
}

/// Moves a new login of the user to its place. The lock has to be held.
fn take_new_login(folders: &Folders) -> io::Result<()> {
    if let Some((new, _)) = new_key(folders) {
        std::fs::rename(new, folders.login.join(LOGIN))?;
    }
    Ok(())
}

/// The file of a key that waits for the next agent, and the key.
fn new_key(folders: &Folders) -> Option<(PathBuf, String)> {
    let new = folders.sign_in.join(key::FILE);
    let key = key::find(&plain::read(&new).ok()?)?;
    Some((new, key))
}

/// Whether the next agent would get a key. Nobody has tried whether it works.
pub(super) fn finds_key(folders: &Folders) -> bool {
    let key = new_key(folders).map(|(_, key)| key).or_else(|| {
        let login = plain::read(&folders.login.join(LOGIN)).ok()?;
        key::find(&login)
    });
    key.is_some_and(|key| leak::one(&key).is_some())
}
