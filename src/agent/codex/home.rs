//! The home of an agent of Codex: its key, our settings and nothing of the user's.
//!
//! Both are files that the agent can't change. The rest is new for each start and gone at
//! the end, so an answer "don't ask again" of one agent never counts for the next. Only a step
//! keeps its conversation, for the next one in it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::key;
use super::settings::{Questions, settings};
use super::thread::Thread;
use crate::agent::copy::{delete, digest};
use crate::agent::home::{Folders, HomeError, LOGIN, make_file, make_folder, prepare};
use crate::agent::leak::{self, Values};
use crate::agent::plain::{self, is_file_with_text};
use crate::agent::steps;
use crate::ai::Program;
use crate::domain::work::{Conversation, WorkId};
use crate::files;
use crate::git::delete_folder;
use crate::paths::create_private_dir;
use crate::pty::{AgentHome, HomeLock};

/// Where Codex looks for its login.
const KEY: &str = "auth.json";
const SETTINGS: &str = "config.toml";
const SERVICE: &str = "openai";
/// Where Codex keeps its conversations.
const SESSIONS: &str = "sessions";

/// What a home is for.
#[derive(Clone, Copy)]
pub(super) enum Use {
    Terminal,
    /// A step in this conversation.
    Step(WorkId, Conversation),
}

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
    folders: Folders,
    folder: PathBuf,
    _lock: HomeLock,
    /// What tells the key from another one.
    used: String,
    /// Where the conversation of a step is kept.
    own: Option<PathBuf>,
    /// What a step goes on with.
    thread: Option<Thread>,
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

    pub(super) fn thread(&self) -> Option<Thread> {
        self.thread
    }

    /// What the conversation had used up before this step. `None` if nobody knows.
    pub fn tokens_before(&self) -> Option<u64> {
        self.thread.map_or(Some(0), |thread| thread.tokens)
    }

    /// Keeps the name of the conversation for the next step. If that fails, the next one
    /// begins a new conversation.
    pub fn remember(&self, thread: Thread) {
        let Some(own) = &self.own else {
            return;
        };
        if let Err(error) = thread.save(own) {
            tracing::warn!("could not keep a conversation of Codex: {}", error.kind());
        }
    }
}

/// Prepares a home for an agent that works in `folder`. This reads and writes files, and it
/// can wait a moment for another one. The values are those that no result may hold. What a
/// company has set in its folder counts for an agent as well.
pub(super) fn open(
    data_dir: &Path,
    folder: &str,
    how: Use,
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
    let (questions, own, thread) = match how {
        Use::Terminal => (Questions::User, None, None),
        Use::Step(work, conversation) => {
            let own = folders.own(&work, conversation.id);
            let thread = begin_or_go_on(&own, conversation)?;
            (Questions::Never, Some(own), thread)
        }
    };
    let (folder_of_step, lock) = steps::begin(&folders)?;
    drop(all);
    let step = StepHome {
        folders,
        folder: folder_of_step,
        _lock: lock.clone(),
        used: digest(key.as_bytes()),
        own,
        thread,
    };
    let settings = settings(folder, questions);
    match fill(&step.folder, &key, &settings, step.own.as_deref()) {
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

/// Codex would only say that it doesn't know the conversation once it runs.
fn begin_or_go_on(own: &Path, conversation: Conversation) -> Result<Option<Thread>, HomeError> {
    let sessions = own.join(SESSIONS);
    if conversation.is_started {
        let thread = Thread::read(own).filter(|thread| thread.is_in(&sessions));
        return thread.map(Some).ok_or(HomeError::Lost);
    }
    if own.symlink_metadata().is_ok() {
        delete_folder(own)?;
    }
    create_private_dir(&sessions)?;
    Ok(None)
}

fn fill(folder: &Path, key: &str, settings: &str, own: Option<&Path>) -> io::Result<AgentHome> {
    let home = folder.join(steps::HOME);
    let files = [(KEY, key::file_with(key)), (SETTINGS, settings.into())];
    for (name, text) in &files {
        files::create(&folder.join(name), text)?;
        make_file(&home.join(name))?;
    }
    if own.is_some() {
        make_folder(&home.join(SESSIONS))?;
    }
    let own = own.map(|own| (SESSIONS, own.join(SESSIONS)));
    Ok(AgentHome {
        own: own.into_iter().collect(),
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
