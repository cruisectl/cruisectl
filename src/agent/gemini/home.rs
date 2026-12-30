//! The home of an agent of Gemini CLI: its key, our settings and nothing of the user's.
//!
//! All of them are files that the agent can't change. The rest is new for each start and gone
//! at the end, so nothing that one agent sets up counts for the next. Only a step keeps its
//! conversation, for the next one in it.

use std::path::{Path, PathBuf};
use std::{fs, io};

use uuid::Uuid;

use super::key::{self, KEY};
use super::meter::{self, Place};
use super::settings::{self, Mode, RULES, SEARCH};
use crate::agent::copy::{delete, digest};
use crate::agent::had;
use crate::agent::home::{Folders, HomeError, LOGIN, make_file, make_folder, prepare};
use crate::agent::leak::LoginValues;
use crate::agent::typed::FILE;
use crate::agent::{plain, steps};
use crate::ai::Program;
use crate::domain::work::{Conversation, WorkId};
use crate::files;
use crate::git::delete_folder;
use crate::paths::create_private_dir;
use crate::pty::{AgentHome, HomeLock};

const SERVICE: &str = "Google";
/// Gemini CLI has all but its key in this folder of its home.
const OWN: &str = ".gemini";
const SETTINGS: &str = "settings.json";
const TRUST: &str = "trustedFolders.json";
/// In a folder without trust, it only reads this one beside its folder.
const VARIABLES: &str = ".env";
/// The settings for a question, as they are called in the folder of the step.
const FOR_QUESTION: &str = "question.json";
/// Where Gemini CLI keeps its conversations. Each project has a folder in there, with one for
/// the conversations, whose files end with the start of their ID.
const KEPT: &str = "tmp";
const DEPTH: usize = 2;
const START_OF_ID: usize = 8;

/// The folder of one agent. As long as somebody has its lock, nobody else touches it.
pub(super) struct StepHome {
    folders: Folders,
    folder: PathBuf,
    _lock: HomeLock,
    /// What tells the key from another one.
    used: String,
    /// Where the conversation of a step is kept, and its ID.
    own: Option<(PathBuf, Uuid)>,
}

impl StepHome {
    /// Nothing of the agent may run any more. Says whether the user has given another key
    /// meanwhile, so that one that didn't work was only an old one.
    pub fn close(self) -> bool {
        delete(&self.folder);
        let login = plain::read(&self.folders.login.join(LOGIN));
        let now = login.ok().and_then(|login| KEY.find(&login));
        now.is_some_and(|(key, _)| digest(key.as_bytes()) != self.used)
    }

    /// The next step begins a new conversation then.
    pub fn forget(&self) {
        if let Some((own, _)) = &self.own {
            delete(own);
        }
    }

    /// The place of the conversation, and its file once there is one.
    pub fn conversation(&self) -> Option<Place> {
        let (own, conversation) = self.own.as_ref()?;
        Some((own.clone(), find(own, *conversation)))
    }

    /// The same for the others of this work.
    pub fn other_conversations(&self) -> Vec<Place> {
        let own = self.own.as_ref().map(|(own, _)| own);
        let all = own.and_then(|own| fs::read_dir(own.parent()?).ok());
        let others = all.into_iter().flatten().filter_map(|entry| {
            let place = entry.ok()?.path();
            let conversation = place.file_name()?.to_str()?.parse().ok()?;
            let file = find(&place, conversation);
            (Some(&place) != own).then_some((place, file))
        });
        others.collect()
    }
}

/// Prepares a home for an agent that works in `folder`. This reads and writes files, and it
/// can wait a moment for another one. The values are those that no result may hold. Only a step
/// has a conversation that is kept.
pub(super) fn open(
    data_dir: &Path,
    folder: &str,
    mode: Mode,
    kept: Option<(WorkId, Conversation)>,
) -> Result<(AgentHome, StepHome, LoginValues), HomeError> {
    let folders = prepare(data_dir, Program::Gemini)?;
    let all = folders.lock()?;
    steps::tidy(&folders)?;
    take_new_login(&folders)?;
    let login = plain::read(&folders.login.join(LOGIN));
    let login = login.map_err(|_| HomeError::NoLogin)?;
    let (key, values) = KEY.find(&login).ok_or(HomeError::NoKey(SERVICE))?;
    let own = match kept {
        Some((work, conversation)) => {
            had::note(&folders, &work, &values)?;
            let own = folders.own(&work, conversation.id);
            begin_or_go_on(&own, conversation)?;
            Some((own, conversation.id))
        }
        None => None,
    };
    let (of_step, lock) = steps::begin(&folders)?;
    drop(all);
    let step = StepHome {
        folders,
        folder: of_step,
        _lock: lock.clone(),
        used: digest(key.as_bytes()),
        own,
    };
    match fill(&step, &key, folder, mode, lock) {
        Ok(home) => Ok((home, step, values)),
        Err(error) => {
            step.close();
            Err(error.into())
        }
    }
}

/// Gemini CLI would only say that it doesn't know the conversation once it runs.
fn begin_or_go_on(own: &Path, conversation: Conversation) -> Result<(), HomeError> {
    if conversation.is_started {
        return match find(own, conversation.id) {
            Some(_) => Ok(()),
            None => Err(HomeError::Lost),
        };
    }
    // The step that began it before can have ended together with cruisectl.
    let owed = meter::owed(own, find(own, conversation.id).as_deref());
    let owed = owed.ok().flatten();
    if own.symlink_metadata().is_ok() {
        delete_folder(own)?;
    }
    create_private_dir(&own.join(KEPT))?;
    meter::begin(own, owed)?;
    Ok(())
}

fn find(own: &Path, conversation: Uuid) -> Option<PathBuf> {
    let id = conversation.to_string();
    steps::find(
        &own.join(KEPT),
        &format!("-{}.jsonl", &id[..START_OF_ID]),
        DEPTH,
    )
}

/// Whether the next step in this conversation begins a new one.
pub(super) fn has_forgotten(folders: &Folders, work: &WorkId, conversation: Uuid) -> bool {
    find(&folders.own(work, conversation), conversation).is_none()
}

fn fill(
    step: &StepHome,
    key: &str,
    folder: &str,
    mode: Mode,
    lock: HomeLock,
) -> io::Result<AgentHome> {
    for (name, text) in [
        (SETTINGS, settings::ours(mode).to_string()),
        (FOR_QUESTION, settings::for_question(mode).to_string()),
        (TRUST, settings::trust(folder).to_string()),
        (RULES, settings::rules(mode)),
        (SEARCH, settings::HIDES_NOTHING.into()),
        (VARIABLES, key::file_with(key)),
    ] {
        files::create(&step.folder.join(name), &text)?;
    }
    let mut home = home_in(&step.folder, steps::HOME, SETTINGS, lock)?;
    if let Some((own, _)) = &step.own {
        make_folder(&home.folder.join(KEPT))?;
        home.own.push((KEPT, own.join(KEPT)));
    }
    Ok(home)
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
    let fixed = [
        (SETTINGS, settings),
        (TRUST, TRUST),
        (RULES, RULES),
        (SEARCH, SEARCH),
    ];
    for (place, _) in fixed {
        make_file(&own.join(place))?;
    }
    Ok(AgentHome {
        fixed: fixed.map(|(place, file)| (place, step.join(file))).into(),
        elsewhere: vec![(home.join(VARIABLES), step.join(VARIABLES))],
        variables: Vec::new(),
        lock: Some(lock),
        ..AgentHome::new(own)
    })
}

/// Moves a new login of the user to its place. What is no key stays where it is, so that a
/// slip while typing doesn't cost the last good one. The lock has to be held.
fn take_new_login(folders: &Folders) -> io::Result<()> {
    if let Some(new) = new_key(folders) {
        std::fs::rename(new, folders.login.join(LOGIN))?;
    }
    Ok(())
}

/// The file of a key that waits for the next agent.
fn new_key(folders: &Folders) -> Option<PathBuf> {
    Some(folders.sign_in.join(FILE)).filter(|new| has_key(new))
}

fn has_key(file: &Path) -> bool {
    plain::read(file).is_ok_and(|login| KEY.find(&login).is_some())
}

/// Whether the next agent would get a key. Nobody has tried whether it works.
pub(super) fn finds_key(folders: &Folders) -> bool {
    new_key(folders).is_some() || has_key(&folders.login.join(LOGIN))
}
