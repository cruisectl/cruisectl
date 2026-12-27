//! The home of an agent of Codex: its key, our settings and nothing of the user's.
//!
//! Both are files that the agent can't change. The rest is new for each start and gone at
//! the end, so an answer "don't ask again" of one agent never counts for the next.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::{key, settings::settings};
use crate::agent::copy::delete;
use crate::agent::home::{Folders, HomeError, LOGIN, make_file, prepare};
use crate::agent::leak::{self, Values};
use crate::agent::plain::{self, is_file_with_text};
use crate::agent::steps;
use crate::ai::Program;
use crate::files;
use crate::pty::{AgentHome, HomeLock};

/// Where Codex looks for its login.
const KEY: &str = "auth.json";
const SETTINGS: &str = "config.toml";
const SERVICE: &str = "openai";

/// Codex takes a key only from another program. Without that, it would open a browser for
/// an account. What the user types isn't shown, and no argument has it.
pub(in crate::agent) fn login_command(folder: &str) -> String {
    let command = Program::Codex.login_command();
    format!(
        "cd '{folder}' && sh -c 'trap \"stty echo; exit 1\" 2; stty -echo; \
         printf \"OpenAI API key: \"; read -r key; stty echo; echo; \
         printf %s \"$key\" | CODEX_HOME=\"$PWD\" {command} --with-api-key'"
    )
}

/// The folder of one agent. As long as somebody has its lock, nobody else touches it.
pub(in crate::agent) struct StepHome {
    folder: PathBuf,
    _lock: HomeLock,
}

impl StepHome {
    /// Nothing of the agent may run any more.
    pub fn close(self) {
        delete(&self.folder);
    }
}

/// Prepares a home for an agent that works in `folder`. This reads and writes files, and it
/// can wait a moment for another one. The values are those that no result may hold. What a
/// company has set in its folder counts for an agent as well.
pub(super) fn open(
    data_dir: &Path,
    folder: &str,
    company: PathBuf,
) -> Result<(AgentHome, StepHome, Values), HomeError> {
    let folders = prepare(data_dir, Program::Codex)?;
    let all = folders.lock()?;
    steps::tidy(&folders)?;
    take_new_login(&folders)?;
    let login = plain::read(&folders.login.join(LOGIN));
    let login = login.map_err(|_| HomeError::NoLogin)?;
    let key = key::find(&login).ok_or(HomeError::NoKey(SERVICE))?;
    // One that doesn't look like a key could not be found in a result later.
    let values = leak::one(&key).ok_or(HomeError::NoKey(SERVICE))?;
    let (own, lock) = steps::begin(&folders)?;
    drop(all);
    let step = StepHome {
        folder: own,
        _lock: lock.clone(),
    };
    match fill(&step.folder, &key, &settings(folder)) {
        Ok(home) => {
            let home = AgentHome {
                lock: Some(lock),
                reads: vec![company],
                ..home
            };
            Ok((home, step, values))
        }
        Err(error) => {
            step.close();
            Err(error.into())
        }
    }
}

fn fill(folder: &Path, key: &str, settings: &str) -> io::Result<AgentHome> {
    let home = folder.join(steps::HOME);
    let files = [(KEY, key::file_with(key)), (SETTINGS, settings.into())];
    for (name, text) in &files {
        files::create(&folder.join(name), text)?;
        make_file(&home.join(name))?;
    }
    Ok(AgentHome {
        fixed: files.map(|(name, _)| (name, folder.join(name))).into(),
        ..AgentHome::new(home)
    })
}

/// Moves a new login of the user to its place. The lock has to be held.
fn take_new_login(folders: &Folders) -> io::Result<()> {
    let new = folders.sign_in.join(KEY);
    // Codex may still be writing it.
    let is_there = is_file_with_text(&new);
    if is_there && plain::read(&new).is_ok_and(|login| key::is_complete(&login)) {
        fs::rename(new, folders.login.join(LOGIN))?;
    }
    Ok(())
}
