//! The home of an agent of Codex: its key, our settings and nothing of the user's.
//!
//! Both are files that the agent can't change. The rest is new for each start and gone at
//! the end, so an answer "don't ask again" of one agent never counts for the next. Only a step
//! keeps its conversation, for the next one in it.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use toml::{Table, Value};
use uuid::Uuid;

use super::key;
use super::meter::Meter;
use super::settings::{Questions, settings};
use super::thread::Thread;
use crate::agent::copy::{delete, digest};
use crate::agent::had;
use crate::agent::home::{Folders, HomeError, LOGIN, make_file, make_folder, prepare};
use crate::agent::leak::{self, LoginValues};
use crate::agent::plain;
use crate::agent::steps;
use crate::agent::used::UsedTokens;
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
pub(super) enum Use {
    /// With how hard it thinks, for which it has no option there.
    Terminal { level: Option<String> },
    /// A step in this conversation.
    Step(WorkId, Conversation),
}
/// What a company demands, which counts more than all settings.
const DEMANDS: &str = "requirements.toml";
/// What else a company can set.
const OF_COMPANY: [&str; 2] = ["managed_config.toml", "config.toml"];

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

    /// Counts what a step does here from now on.
    pub(super) fn meter(&self, most: u32) -> Option<Meter> {
        let own = self.own.as_ref()?;
        Some(Meter::new(own.join(SESSIONS), self.thread, most))
    }

    /// What the conversation had used up before this step. `None` if nobody knows. What
    /// the first step of a conversation took isn't counted if it ended together with cruisectl.
    pub fn tokens_before(&self) -> Option<UsedTokens> {
        let nothing = Some(UsedTokens::NOTHING);
        self.thread.map_or(nothing, |thread| thread.used())
    }

    /// Keeps the name of the conversation for the next step. Without one, or if that fails,
    /// the next step begins a new conversation.
    pub fn remember(&self, thread: Option<Thread>) {
        let Some(own) = &self.own else {
            return;
        };
        let kept = match thread {
            Some(thread) => thread.save(own),
            None => Thread::forget(own),
        };
        if let Err(error) = kept {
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
    company: &Path,
) -> Result<(AgentHome, StepHome, LoginValues), HomeError> {
    let folders = prepare(data_dir, Program::Codex)?;
    let all = folders.lock()?;
    steps::tidy(&folders)?;
    take_new_login(&folders)?;
    let login = plain::read(&folders.login.join(LOGIN));
    let login = login.map_err(|_| HomeError::NoLogin)?;
    let key = key::find(&login).ok_or(HomeError::NoKey(SERVICE))?;
    // One that doesn't look like a key could not be found in a result later.
    let values = leak::one(&key).ok_or(HomeError::NoKey(SERVICE))?;
    let (questions, level, own, thread) = match how {
        Use::Terminal { level } => (Questions::User, level, None, None),
        Use::Step(work, conversation) => {
            had::note(&folders, &work, &values)?;
            let own = folders.own(&work, conversation.id);
            let thread = begin_or_go_on(&own, conversation)?;
            (Questions::Never, None, Some(own), thread)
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
    let own = step.own.as_deref();
    match fill(
        &step.folder,
        &key,
        &settings(folder, questions, level.as_deref()),
        own,
        company,
    ) {
        Ok(home) => {
            let home = AgentHome {
                lock: Some(lock),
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
        let thread = Thread::read(own).filter(|thread| thread.file_in(&sessions).is_some());
        return thread.map(Some).ok_or(HomeError::Lost);
    }
    if own.symlink_metadata().is_ok() {
        delete_folder(own)?;
    }
    create_private_dir(&sessions)?;
    Ok(None)
}

/// Whether the next step in this conversation begins a new one.
pub(in crate::agent) fn has_forgotten(folders: &Folders, work: &WorkId, id: Uuid) -> bool {
    Thread::read(&folders.own(work, id)).is_none()
}

/// `own` is there for a step.
fn fill(
    folder: &Path,
    key: &str,
    settings: &str,
    own: Option<&Path>,
    company: &Path,
) -> io::Result<AgentHome> {
    let home = folder.join(steps::HOME);
    let files = [(KEY, key::file_with(key)), (SETTINGS, settings.into())];
    for (name, text) in &files {
        files::create(&folder.join(name), text)?;
        make_file(&home.join(name))?;
    }
    if own.is_some() {
        make_folder(&home.join(SESSIONS))?;
    }
    let (mut reads, mut elsewhere) = (vec![company.to_path_buf()], Vec::new());
    if own.is_none() {
        let demands = folder.join(DEMANDS);
        files::create(&demands, &with_questions(&company.join(DEMANDS))?)?;
        elsewhere.push((company.join(DEMANDS), demands));
        // The folder itself would lie below ours, and nothing new can be shown in there.
        reads = OF_COMPANY.map(|name| company.join(name)).into();
    }
    let own = own.map(|own| (SESSIONS, own.join(SESSIONS)));
    Ok(AgentHome {
        own: own.into_iter().collect(),
        fixed: files.map(|(name, _)| (name, folder.join(name))).into(),
        reads,
        elsewhere,
        ..AgentHome::new(home)
    })
}

/// What the company demands, and that Codex asks in every folder. Our settings only say so for
/// the work folder, and the user can go to another one in the terminal.
fn with_questions(demands: &Path) -> io::Result<String> {
    let text = match plain::read(demands) {
        Ok(text) => String::from_utf8(text).map_err(io::Error::other)?,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let mut demands: Table = text.parse().map_err(io::Error::other)?;
    let policies = Value::from(vec!["untrusted"]);
    demands.insert("allowed_approval_policies".into(), policies);
    Ok(demands.to_string())
}

/// Moves a new login of the user to its place. The lock has to be held.
fn take_new_login(folders: &Folders) -> io::Result<()> {
    if let Some((new, _)) = new_login(folders) {
        fs::rename(new, folders.login.join(LOGIN))?;
    }
    Ok(())
}

/// The file of a login that waits for the next agent, and what is in it.
fn new_login(folders: &Folders) -> Option<(PathBuf, Vec<u8>)> {
    let new = folders.sign_in.join(KEY);
    let login = plain::read(&new).ok()?;
    // Codex may still be writing it.
    key::is_complete(&login).then_some((new, login))
}

/// Whether the next agent would get a key. Nobody has tried whether it works.
pub(super) fn finds_key(folders: &Folders) -> bool {
    let login = match new_login(folders) {
        Some((_, login)) => Ok(login),
        None => plain::read(&folders.login.join(LOGIN)),
    };
    let key = login.ok().and_then(|login| key::find(&login));
    key.is_some_and(|key| leak::one(&key).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Codex could then ask less than the company wants, and nobody would know.
    #[test]
    fn demands_that_nobody_can_read_are_an_error() {
        let folder = tempfile::TempDir::new().expect("temp dir");
        let demands = folder.path().join(DEMANDS);
        assert!(with_questions(&demands).is_ok(), "there are none");
        for text in [&b"rules = ["[..], b"\xff"] {
            fs::write(&demands, text).expect("write");
            assert!(with_questions(&demands).is_err());
        }
        fs::remove_file(&demands).expect("remove");
        fs::create_dir(&demands).expect("create");
        assert!(with_questions(&demands).is_err());
    }

    /// The key is in there already, and nobody else would delete it before the next start.
    #[test]
    fn a_start_that_fails_leaves_no_key_behind() {
        let folder = tempfile::TempDir::new().expect("temp dir");
        let company = folder.path().join("company");
        fs::create_dir(&company).expect("create");
        fs::write(company.join(DEMANDS), "rules = [").expect("write");
        let folders = prepare(folder.path(), Program::Codex).expect("folders");
        let login = key::file_with("made-up-value-0123456789");
        fs::write(folders.login.join(LOGIN), login).expect("write");

        let how = Use::Terminal { level: None };
        let opened = open(folder.path(), "/work", how, &company);

        assert!(matches!(opened, Err(HomeError::Unusable(_))));
        let left = fs::read_dir(&folders.steps).expect("read").count();
        assert_eq!(left, 0);
    }
}
