//! The folder in which `OpenCode` finds a key and nothing of the user's.
//!
//! It keeps all logins in the same file as the conversations. So an agent gets no login
//! at all, only the key for the one service that it uses, as a file that it can't change.
//! There is nothing to take back from it: a key is never renewed.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::key;
use crate::agent::copy::{delete, digest};
use crate::agent::had;
use crate::agent::home::{Folders, HomeError, LOGIN, make_file, make_folder, prepare};
use crate::agent::leak::{self, LoginValues};
use crate::agent::plain;
use crate::agent::steps;
use crate::ai::Program;
use crate::domain::work::{Conversation, WorkId};
use crate::files;
use crate::git::delete_folder;
use crate::paths::create_private_dir;
use crate::pty::{AgentHome, HomeLock};

/// The file with the key, in the home and beside it.
pub(in crate::agent) const KEY: &str = "key";
/// All that is left of a step for the next one in its conversation.
pub(super) const CONVERSATION: &str = "conversation";
/// The file in there.
pub(super) const DATABASE: &str = "opencode.db";
/// Where it looks for settings, agents, plugins and skills. It looks there again whenever
/// something changes, so that must not be possible.
const SETTINGS: &str = "opencode";
/// Gone after the step.
const FRESH: [&str; 3] = ["cache", "data", "state"];

/// The user picks a service and gives its key. `OpenCode` would keep it in its database,
/// which nothing else can read, so it has to write it down for us. Without a data folder
/// of its own, it would take over the logins that the user already has.
pub(in crate::agent) fn login_command(folder: &str) -> String {
    let command = Program::OpenCode.login_command();
    let own = format!(r#"XDG_DATA_HOME="$PWD" OPENCODE_DB="$PWD/{DATABASE}""#);
    format!(
        "cd '{folder}' && {own} {command} --standalone && {own} opencode auth export --standalone \
         >{LOGIN}"
    )
}

/// The folder of one step. As long as somebody has its lock, nobody else touches it.
pub(in crate::agent) struct StepHome {
    folders: Folders,
    folder: PathBuf,
    _lock: HomeLock,
    /// The service of the key, and what tells the key from another one. A model on this
    /// computer needs none.
    used: Option<(&'static str, String)>,
}

impl StepHome {
    /// Nothing of the step may run any more. Says whether the user has given another key
    /// meanwhile, so that one that didn't work was only an old one.
    pub fn close(self) -> bool {
        delete(&self.folder);
        let Some((service, used)) = self.used else {
            return false;
        };
        let logins = plain::read(&self.folders.login.join(LOGIN));
        let now = logins.ok().and_then(|logins| key::find(&logins, service));
        now.is_some_and(|key| digest(key.as_bytes()) != used)
    }
}

/// Prepares a home for one step of this conversation, with the key for this service, if it
/// needs one. This reads and writes files, and it can wait a moment for another one. The
/// values are those that no result may hold. What a company has set in its folder counts
/// for an agent as well.
pub(super) fn open(
    data_dir: &Path,
    work: &WorkId,
    conversation: Conversation,
    service: Option<&'static str>,
    company: PathBuf,
) -> Result<(AgentHome, StepHome, LoginValues), HomeError> {
    let folders = prepare(data_dir, Program::OpenCode)?;
    let all = folders.lock()?;
    steps::tidy(&folders)?;
    take_new_login(&folders)?;
    let key = service.map(|service| key_for(&folders, service));
    let key = key.transpose()?;
    let (key, values) = key.unzip();
    let values = values.unwrap_or_default();
    had::note(&folders, work, &values)?;
    let own = folders.own(work, conversation.id);
    begin_or_go_on(&own, conversation)?;
    if key.is_some() && folders.steps.to_string_lossy().contains('}') {
        let why = "OpenCode can't use a key in a folder with a } in its name.";
        return Err(HomeError::Unusable(why.into()));
    }
    let (folder, lock) = steps::begin(&folders)?;
    drop(all);
    let step = StepHome {
        folders,
        folder,
        _lock: lock.clone(),
        used: service.zip(key.as_ref().map(|key| digest(key.as_bytes()))),
    };
    match fill(&step.folder, key.as_deref(), own) {
        Ok(home) => {
            let home = AgentHome {
                lock: Some(lock),
                reads: vec![company],
                ..home
            };
            Ok((home, step, values))
        }
        Err(error) => {
            delete(&step.folder);
            Err(error.into())
        }
    }
}

fn key_for(folders: &Folders, service: &'static str) -> Result<(String, LoginValues), HomeError> {
    let logins = plain::read(&folders.login.join(LOGIN));
    let logins = logins.map_err(|_| HomeError::NoLogin)?;
    let key = key::find(&logins, service).ok_or(HomeError::NoKey(service))?;
    // One that doesn't look like a key could not be found in a result later.
    let values = leak::one(&key).ok_or(HomeError::NoKey(service))?;
    Ok((key, values))
}

fn fill(folder: &Path, key: Option<&str>, own: PathBuf) -> io::Result<AgentHome> {
    let home = folder.join(steps::HOME);
    let mut fixed = Vec::new();
    if let Some(key) = key {
        files::create(&folder.join(KEY), key)?;
        make_file(&home.join(KEY))?;
        fixed.push((KEY, folder.join(KEY)));
    }
    for name in FRESH.into_iter().chain([CONVERSATION, SETTINGS]) {
        make_folder(&home.join(name))?;
    }
    Ok(AgentHome {
        own: vec![(CONVERSATION, own)],
        empty: vec![SETTINGS],
        fixed,
        ..AgentHome::new(home)
    })
}

/// `OpenCode` would begin a conversation anew without a word if it is gone, and go on
/// with one of which we think that it hasn't begun.
fn begin_or_go_on(own: &Path, conversation: Conversation) -> Result<(), HomeError> {
    let missing = |path: &Path| match path.symlink_metadata() {
        Ok(_) => Ok(false),
        Err(error) => match error.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory => Ok(true),
            _ => Err(error),
        },
    };
    if conversation.is_started {
        if missing(&own.join(DATABASE))? {
            return Err(HomeError::Lost);
        }
        return Ok(());
    }
    if !missing(own)? {
        delete_folder(own)?;
    }
    create_private_dir(own)?;
    Ok(())
}

/// Moves a new login of the user to its place. The lock has to be held.
fn take_new_login(folders: &Folders) -> io::Result<()> {
    if let Some((new, _)) = new_logins(folders) {
        fs::rename(new, folders.login.join(LOGIN))?;
    }
    Ok(())
}

/// The file of the logins that wait for the next agent, and what is in it.
fn new_logins(folders: &Folders) -> Option<(PathBuf, Vec<u8>)> {
    let new = folders.sign_in.join(LOGIN);
    let logins = plain::read(&new).ok()?;
    // The program may still be writing it.
    key::is_complete(&logins).then_some((new, logins))
}

/// Whether the next agent would get a key for this service. Nobody has tried whether it works.
pub(super) fn finds_key(folders: &Folders, service: &str) -> bool {
    let logins = match new_logins(folders) {
        Some((_, logins)) => Ok(logins),
        None => plain::read(&folders.login.join(LOGIN)),
    };
    let key = logins.ok().and_then(|logins| key::find(&logins, service));
    key.is_some_and(|key| leak::one(&key).is_some())
}
