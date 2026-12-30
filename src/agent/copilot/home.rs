//! The home of a step of Copilot: our settings, the token and nothing of the user's.
//!
//! It is new for each step and gone at the end, so nothing that one agent sets up counts for
//! the next. Only the conversation is kept, for the next step in it.

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde_json::json;
use uuid::Uuid;

use super::meter::{self, Conversations};
use crate::agent::copy::{delete, digest};
use crate::agent::had;
use crate::agent::home::{Folders, HomeError, LOGIN, make_file, make_folder, prepare};
use crate::agent::leak::LoginValues;
use crate::agent::typed::{FILE, TypedKey};
use crate::agent::{Rights, plain, steps};
use crate::ai::Program;
use crate::domain::work::{Conversation, WorkId};
use crate::files;
use crate::git::delete_folder;
use crate::paths::create_private_dir;
use crate::pty::{AgentHome, HomeLock, HomeSecret};

/// Only such a token has rights that the user has chosen one by one. The others are logins that
/// may do more, such as `gho_` of the GitHub CLI.
pub(super) const TOKEN: TypedKey = TypedKey {
    name: "COPILOT_GITHUB_TOKEN",
    called: "GitHub token",
    start: "github_pat_",
    wrong: "This is no fine-grained token. Those begin with github_pat_.",
};
const SERVICE: &str = "GitHub Copilot";
const SETTINGS: &str = "settings.json";
/// Where Copilot keeps its conversations. Each has a folder with its ID.
const KEPT: &str = "session-state";
const EVENTS: &str = "events.jsonl";
/// For its search.
pub(super) const SEARCH: &str = "ripgreprc";
/// Otherwise the search leaves out what a file such as `.ignore` in the branch names.
const HIDES_NOTHING: &str = "--no-ignore-dot\n--hidden\n";

/// The folder of one step. As long as somebody has its lock, nobody else touches it.
pub(super) struct StepHome {
    folders: Folders,
    folder: PathBuf,
    _lock: HomeLock,
    /// What tells the token from another one.
    used: String,
    /// Where the conversation is kept.
    own: PathBuf,
    conversation: Uuid,
}

pub(super) struct Opened {
    pub home: AgentHome,
    pub step: StepHome,
}

impl StepHome {
    /// Nothing of the agent may run any more. Says whether the user has given another token
    /// meanwhile, so that one that didn't work was only an old one.
    pub fn close(self) -> bool {
        delete(&self.folder);
        let login = plain::read(&self.folders.login.join(LOGIN));
        let now = login.ok().and_then(|login| TOKEN.find(&login));
        now.is_some_and(|(token, _)| digest(token.as_bytes()) != self.used)
    }

    /// The next step begins a new conversation then.
    pub fn forget(&self) {
        delete(&self.own);
    }

    /// Where this conversation and the others of the same work are written down.
    pub fn conversations(&self) -> Conversations {
        let all = self.own.parent().and_then(|work| fs::read_dir(work).ok());
        let others = all.into_iter().flatten().filter_map(|entry| {
            let own = entry.ok()?.path();
            let conversation: Uuid = own.file_name()?.to_str()?.parse().ok()?;
            (own != self.own).then(|| (events(&own, conversation), own))
        });
        Conversations {
            this: (events(&self.own, self.conversation), self.own.clone()),
            others: others.collect(),
        }
    }
}

/// This reads and writes files, and it can wait a moment for another one. The values are those
/// that no result may hold.
pub(super) fn open(
    data_dir: &Path,
    work: WorkId,
    conversation: Conversation,
    rights: Rights,
) -> Result<(Opened, LoginValues), HomeError> {
    let folders = prepare(data_dir, Program::Copilot)?;
    let all = folders.lock()?;
    steps::tidy(&folders)?;
    take_new_login(&folders)?;
    let login = plain::read(&folders.login.join(LOGIN));
    let login = login.map_err(|_| HomeError::NoLogin)?;
    let (token, values) = TOKEN.find(&login).ok_or(HomeError::NoKey(SERVICE))?;
    had::note(&folders, &work, &values)?;
    let own = folders.own(&work, conversation.id);
    begin_or_go_on(&own, conversation)?;
    let (of_step, lock) = steps::begin(&folders)?;
    drop(all);
    let step = StepHome {
        folders,
        folder: of_step,
        _lock: lock.clone(),
        used: digest(token.as_bytes()),
        own,
        conversation: conversation.id,
    };
    match fill(&step, token, rights, lock) {
        Ok(home) => Ok((Opened { home, step }, values)),
        Err(error) => {
            step.close();
            Err(error.into())
        }
    }
}

/// Copilot would only say that it doesn't know the conversation once it runs.
fn begin_or_go_on(own: &Path, conversation: Conversation) -> Result<(), HomeError> {
    let events = events(own, conversation.id);
    if conversation.is_started {
        return if is_file(&events) {
            Ok(())
        } else {
            Err(HomeError::Lost)
        };
    }
    // The step that began it before can have ended together with cruisectl.
    let owed = meter::owed(own, &events);
    if own.symlink_metadata().is_ok() {
        delete_folder(own)?;
    }
    create_private_dir(&own.join(KEPT))?;
    meter::begin(own, owed)?;
    Ok(())
}

fn events(own: &Path, conversation: Uuid) -> PathBuf {
    let kept = own.join(KEPT).join(conversation.to_string());
    kept.join(EVENTS)
}

/// An agent could have put a link into the place of a file or of a folder around it.
fn is_file(events: &Path) -> bool {
    let is_folder = |folder: &Path| folder.symlink_metadata().is_ok_and(|about| about.is_dir());
    let mut around = events.ancestors().skip(1).take(2);
    around.all(is_folder) && events.symlink_metadata().is_ok_and(|about| about.is_file())
}

/// Whether the next step in this conversation begins a new one.
pub(super) fn has_forgotten(folders: &Folders, work: &WorkId, conversation: Uuid) -> bool {
    !is_file(&events(&folders.own(work, conversation), conversation))
}

/// Without programs that Copilot would start by itself, and without what it would do on GitHub
/// or write into commits.
fn settings() -> String {
    json!({
        "disableAllHooks": true,
        "extensions": { "enabled": false },
        "autoUpdate": false,
        "experimental": false,
        "includeCoAuthoredBy": false,
        "memory": false,
        "ide": { "autoConnect": false },
        "remoteExport": false,
    })
    .to_string()
}

fn fill(step: &StepHome, token: String, rights: Rights, lock: HomeLock) -> io::Result<AgentHome> {
    let folder = step.folder.join(steps::HOME);
    let mut fixed = vec![(SETTINGS, settings())];
    // One that builds has no use for more.
    if rights != Rights::Write {
        fixed.push((SEARCH, HIDES_NOTHING.into()));
    }
    for (name, text) in &fixed {
        files::create(&step.folder.join(name), text)?;
        make_file(&folder.join(name))?;
    }
    make_folder(&folder.join(KEPT))?;
    let fixed = fixed.into_iter();
    Ok(AgentHome {
        fixed: fixed
            .map(|(name, _)| (name, step.folder.join(name)))
            .collect(),
        own: vec![(KEPT, step.own.join(KEPT))],
        // No file of the home has it, and Copilot keeps it from the commands of the agent. One
        // that looks for it can still find it, which is why it may only be such a token.
        secrets: vec![HomeSecret {
            name: TOKEN.name,
            value: token.into(),
        }],
        lock: Some(lock),
        ..AgentHome::new(folder)
    })
}

/// Moves a new login of the user to its place. What is no token stays where it is, so that a
/// slip while typing doesn't cost the last good one. The lock has to be held.
fn take_new_login(folders: &Folders) -> io::Result<()> {
    if let Some(new) = new_token(folders) {
        fs::rename(new, folders.login.join(LOGIN))?;
    }
    Ok(())
}

/// The file of a token that waits for the next agent.
fn new_token(folders: &Folders) -> Option<PathBuf> {
    Some(folders.sign_in.join(FILE)).filter(|new| has_token(new))
}

fn has_token(file: &Path) -> bool {
    plain::read(file).is_ok_and(|login| TOKEN.find(&login).is_some())
}

/// Whether the next agent would get a token. Nobody has tried whether it works.
pub(super) fn finds_token(folders: &Folders) -> bool {
    new_token(folders).is_some() || has_token(&folders.login.join(LOGIN))
}
