//! The home of an agent of Antigravity CLI: its key, our settings and nothing of the user's.
//!
//! It is new for each start and gone at the end, so nothing that one agent sets up counts for
//! the next. Only a step keeps its conversation, for the next one in it. The agent can change
//! what Antigravity CLI writes for itself, but none of our files, and it can add none beside
//! them.

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde_json::Value;
use uuid::Uuid;

use super::company::PLACE;
use super::key::{KEY, SERVICE};
use super::settings::{self, AGENT, Mode};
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
use crate::pty::{AgentHome, HomeLock, HomeSecret};

/// What it writes itself is all in here.
const OWN: &str = ".gemini/antigravity-cli";
const SETTINGS: &str = "settings.json";
/// It starts in this one, beside its own folder.
const EMPTY: &str = "empty";
const BEFORE_COMMANDS: &str = "before-commands.sh";
/// Where it keeps a conversation, and what the agent notes in it. In both, the name is the ID.
const KEPT: [&str; 2] = [CONVERSATIONS, BRAIN];
const CONVERSATIONS: &str = "conversations";
const BRAIN: &str = "brain";
const END_OF_CONVERSATION: &str = "db";
/// The parts of a long task are in this folder of the step.
const TASK: &str = "task";

/// The folder of one agent. As long as somebody has its lock, nobody else touches it.
pub(super) struct StepHome {
    folders: Folders,
    folder: PathBuf,
    _lock: HomeLock,
    /// What tells the key from another one.
    used: String,
    /// Where the conversation of a step is kept.
    own: Option<PathBuf>,
    /// What Antigravity CLI takes for the home folder. A conversation remembers it, and runs its
    /// commands from there. So for a step it is the same one each time, beside the conversation.
    around: PathBuf,
}

pub(super) struct Opened {
    pub home: AgentHome,
    pub step: StepHome,
    /// The conversation to go on with, as Antigravity CLI calls it.
    pub goes_on: Option<Uuid>,
}

/// What a home is for, with names that can't end a rule or a setting.
pub(super) struct Wanted {
    pub mode: Mode,
    /// The work folder.
    pub folder: String,
    /// The temporary folder, as the agent sees it.
    pub temp: String,
    /// The home folder of the user, in which their other programs find their files.
    pub home: String,
    /// Only a step has a conversation that is kept.
    pub kept: Option<(WorkId, Conversation)>,
}

impl StepHome {
    /// Nothing of the agent may run any more. Says whether the user has given another key
    /// meanwhile, so that one that didn't work was only an old one.
    pub fn close(self) -> bool {
        delete(&self.folder);
        delete(&self.around);
        let login = plain::read(&self.folders.login.join(LOGIN));
        let now = login.ok().and_then(|login| KEY.find(&login));
        now.is_some_and(|(key, _)| digest(key.as_bytes()) != self.used)
    }

    /// The next step begins a new conversation then.
    pub fn forget(&self) {
        if let Some(own) = &self.own {
            delete(own);
        }
    }

    /// Where the agent has its notes, and Antigravity CLI writes down each answer.
    pub fn brain(&self) -> Option<PathBuf> {
        self.own.as_ref().map(|own| own.join(BRAIN))
    }

    /// Saves the parts of a long task, and says where they are.
    pub fn save_task(&self, parts: &[&str]) -> io::Result<(PathBuf, Vec<PathBuf>)> {
        let folder = self.folder.join(TASK);
        create_private_dir(&folder)?;
        let mut files = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let file = folder.join(format!("part-{}.txt", index + 1));
            files::create(&file, part)?;
            files.push(file);
        }
        Ok((folder, files))
    }
}

/// Prepares a home. This reads and writes files, and it can wait a moment for another one. The
/// values are those that no result may hold.
pub(super) fn open(data_dir: &Path, wanted: &Wanted) -> Result<(Opened, LoginValues), HomeError> {
    let folders = prepare(data_dir, Program::Antigravity)?;
    let all = folders.lock()?;
    steps::tidy(&folders)?;
    take_new_login(&folders)?;
    let login = plain::read(&folders.login.join(LOGIN));
    let login = login.map_err(|_| HomeError::NoLogin)?;
    let (key, values) = KEY.find(&login).ok_or(HomeError::NoKey(SERVICE))?;
    let (own, goes_on) = match wanted.kept {
        Some((work, conversation)) => {
            had::note(&folders, &work, &values)?;
            let own = folders.own(&work, conversation.id);
            let goes_on = begin_or_go_on(&own, conversation)?;
            (Some(own), goes_on)
        }
        None => (None, None),
    };
    let (of_step, lock) = steps::begin(&folders)?;
    drop(all);
    let around = own.as_ref().unwrap_or(&of_step).join(steps::HOME);
    let step = StepHome {
        folders,
        folder: of_step,
        _lock: lock.clone(),
        used: digest(key.as_bytes()),
        own,
        around,
    };
    match fill(&step, key, wanted, lock) {
        Ok(home) => {
            let opened = Opened {
                home,
                step,
                goes_on,
            };
            Ok((opened, values))
        }
        Err(error) => {
            step.close();
            Err(error.into())
        }
    }
}

/// Antigravity CLI would only say that it doesn't know the conversation once it runs.
fn begin_or_go_on(own: &Path, conversation: Conversation) -> Result<Option<Uuid>, HomeError> {
    if conversation.is_started {
        return find(own).map(Some).ok_or(HomeError::Lost);
    }
    // The step that began it before can have ended together with cruisectl.
    if own.symlink_metadata().is_ok() {
        delete_folder(own)?;
    }
    for name in KEPT {
        create_private_dir(&own.join(name))?;
    }
    Ok(None)
}

/// The conversation in this folder. Antigravity CLI chooses the ID, and only ever begins one in
/// there. If there are more, nobody knows which one is meant.
fn find(own: &Path) -> Option<Uuid> {
    let all = fs::read_dir(own.join(CONVERSATIONS)).ok()?;
    let mut found = all.flatten().filter_map(|entry| {
        let name = PathBuf::from(entry.file_name());
        // This doesn't follow links.
        let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
        let is_one = is_file
            && name
                .extension()
                .is_some_and(|end| end == END_OF_CONVERSATION);
        name.file_stem()
            .filter(|_| is_one)?
            .to_str()?
            .parse::<Uuid>()
            .ok()
    });
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// Whether the next step in this conversation begins a new one.
pub(super) fn has_forgotten(folders: &Folders, work: &WorkId, conversation: Uuid) -> bool {
    find(&folders.own(work, conversation)).is_none()
}

fn fill(step: &StepHome, key: String, wanted: &Wanted, lock: HomeLock) -> io::Result<AgentHome> {
    let Wanted {
        mode,
        folder,
        temp,
        home: of_user,
        ..
    } = wanted;
    let around = &step.around;
    // An earlier step can have ended together with cruisectl.
    if around.symlink_metadata().is_ok() {
        delete_folder(around)?;
    }
    let own = around.join(OWN);
    let empty = around.join(EMPTY);
    let text = |path: &Path| path.to_str().map(String::from).ok_or(io::ErrorKind::Other);
    let empty_name = text(&empty)?;

    create_private_dir(&own)?;
    make_file(&own.join(SETTINGS))?;
    if *mode == Mode::Terminal {
        let cache = own.join("cache");
        make_folder(&cache)?;
        save(&cache.join("onboarding.json"), &settings::seen())?;
    }
    let permissions = settings::permissions(*mode, folder, temp);
    let ours = step.folder.join(SETTINGS);
    save(&ours, &settings::ours(&permissions, &empty_name))?;
    let admin = step.folder.join("admin.json");
    save(&admin, &settings::admin())?;
    let project = step.folder.join("project.json");
    save(&project, &settings::project())?;
    let agent = step.folder.join("agent.md");
    files::create(&agent, settings::agent(*mode, folder))?;
    let before = step.folder.join(BEFORE_COMMANDS);
    let script = settings::before_commands(of_user, folder, &empty_name);
    files::create(&before, &script)?;

    let mut kept = Vec::new();
    for name in KEPT {
        make_folder(&own.join(name))?;
        kept.extend(step.own.as_ref().map(|all| (name, all.join(name))));
    }
    let before_place = around.join(BEFORE_COMMANDS);
    let config = around.join(".gemini/config");
    Ok(AgentHome {
        own: kept,
        fixed: vec![(SETTINGS, ours)],
        variables: variables(&text(around)?, &text(&before_place)?),
        elsewhere: vec![
            (config.join(format!("agents/{AGENT}.md")), agent),
            (config.join("projects/default-cli-project.json"), project),
            (before_place, before),
            (PLACE.into(), admin),
        ],
        starts_in: Some(empty),
        // It takes the key in no other way. A command of the agent that looks for it can find
        // it, so it should be one for nothing else.
        secrets: vec![HomeSecret {
            name: KEY.name,
            value: key.into(),
        }],
        lock: Some(lock),
        ..AgentHome::new(own)
    })
}

fn save(file: &Path, value: &Value) -> io::Result<()> {
    files::create(file, value.to_string())
}

fn variables(home: &str, before_commands: &str) -> Vec<(String, String)> {
    let all = [
        ("HOME", home),
        ("BASH_ENV", before_commands),
        ("AGY_CLI_DISABLE_AUTO_UPDATE", "true"),
        ("ANTIGRAVITY_DISABLE_TELEMETRY", "true"),
        // Otherwise it goes on for a long time without a word when its service refuses.
        ("AGY_CLI_MODEL_API_MAX_RETRIES", "3"),
        // It is written in Go, which adds a hidden name to each connection. Nobody can check
        // that one, so our proxy would refuse all of them.
        ("GODEBUG", "tlsechgrease=0"),
    ];
    all.map(|(name, value)| (name.into(), value.into())).into()
}

/// Moves a new login of the user to its place. What is no key stays where it is, so that a
/// slip while typing doesn't cost the last good one. The lock has to be held.
fn take_new_login(folders: &Folders) -> io::Result<()> {
    if let Some(new) = new_key(folders) {
        fs::rename(new, folders.login.join(LOGIN))?;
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
