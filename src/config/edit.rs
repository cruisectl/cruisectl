//! Saves an account, the source of the stories, a repo, its setup or an agent for it in the settings, and leaves all the rest as it is.

use std::fs::{self, File, TryLockError};
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::setup::{quoted, render_issues, render_jira, render_repo, render_repo_in_list, shorten};
use super::{AgentEntry, Config, IssuesConfig, JiraConfig, TokenFrom, expand_home};
use crate::files;
use crate::paths::create_private_dir;

/// How often to ask for the lock. Its holder writes one small file.
const TRIES: u32 = 150;
const TRY_PAUSE: Duration = Duration::from_millis(20);

/// Says how the user can do it.
#[derive(Debug, thiserror::Error)]
#[error("Could not change {}: {why}. {instead}", file.display())]
pub struct EditError {
    file: PathBuf,
    why: String,
    instead: String,
}

/// What became of a repo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    Now,
    /// The settings had it already.
    Before,
    /// There is no such folder any more.
    Gone,
}

/// What became of a yes for an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Allowed {
    Now,
    /// All of the folders allowed it already.
    Before,
    /// The settings don't have all of the folders any more, so nothing was changed.
    Gone,
    /// They say something else than what the user has seen, so nothing was changed.
    Changed,
}

/// What became of a yes to a setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupSaved {
    /// The settings have it.
    Yes,
    /// They have no such repo any more, or another setup than the user has seen there. Nothing
    /// was changed.
    Changed,
}

fn add_lines(lines: &str) -> String {
    let lines = lines.trim_end();
    format!("Make sure that it has these lines:\n{lines}")
}

/// Adds what the file lacks of the account, and makes the file if there is none. Fails
/// if it says something else about the account, for example because it was edited a
/// moment ago.
pub fn complete(file: &Path, home: Option<&Path>, jira: &JiraConfig) -> Result<(), EditError> {
    let try_it = || {
        let old = Old::read(file, home)?;
        if old.config.jira.as_ref().is_some_and(|old| has(old, jira)) {
            return Ok(());
        }
        let wanted = with_account(&old.config, jira);
        old.change(candidates(&old.text, jira), &wanted, home)
    };
    try_it().map_err(|why| EditError {
        file: file.to_path_buf(),
        why,
        instead: add_lines(&render_jira(jira)),
    })
}

/// Says whose issues are the stories. Fails if the settings name others, or an account of
/// Jira, for example because somebody edited them a moment ago.
pub fn add_issues(
    file: &Path,
    home: Option<&Path>,
    issues: &IssuesConfig,
) -> Result<(), EditError> {
    let table = render_issues(issues);
    let mut instead = add_lines(&table);
    let mut try_it = || {
        let old = Old::read(file, home)?;
        if old.config.issues.as_ref() == Some(issues) {
            return Ok(());
        }
        if old.config.jira.is_some() {
            instead = "Remove [jira] first, or use another profile.".into();
            return Err("it has an account of Jira".to_string());
        }
        let wanted = Config {
            issues: Some(issues.clone()),
            ..old.config.clone()
        };
        old.change(vec![appended(&old.text, &table)], &wanted, home)
    };
    let result = try_it();
    result.map_err(|why| EditError {
        file: file.to_path_buf(),
        why,
        instead,
    })
}

/// Adds a repo that no agent may see, unless it is there already. `path` has to be
/// absolute.
pub fn add_repo(
    file: &Path,
    home: Option<&Path>,
    path: &Path,
    projects: &[String],
) -> Result<Added, EditError> {
    let short = shorten(path, home);
    let table = render_repo(&short, projects);
    let try_it = || {
        let old = Old::read(file, home)?;
        if has_repo(&old.config, path) {
            return Ok(Added::Before);
        }
        // What the lines mean is what the settings should have in the end.
        let alone = Config::parse(&table, home).unwrap_or_default();
        if alone.repos.iter().all(|repo| repo.path != path) {
            return Ok(Added::Gone);
        }
        let mut wanted = old.config.clone();
        wanted.repos.extend(alone.repos);
        wanted.ai.projects.extend(alone.ai.projects);
        let mut candidates = vec![appended(&old.text, &table)];
        candidates.extend(in_list(&old.text, &render_repo_in_list(&short, projects)));
        old.change(candidates, &wanted, home).map(|()| Added::Now)
    };
    try_it().map_err(|why| EditError {
        file: file.to_path_buf(),
        why,
        instead: add_lines(&table),
    })
}

/// Says which login cruisectl uses for GitHub.
pub fn set_login(file: &Path, home: Option<&Path>, login: TokenFrom) -> Result<(), EditError> {
    change_login(file, home, login, |old| old != login)
}

/// Keeps cruisectl from the login of gh until the user says yes to it. Settings that name a
/// login stay as they are.
pub fn close_login(file: &Path, home: Option<&Path>) -> Result<(), EditError> {
    change_login(file, home, TokenFrom::Own, |old| old == TokenFrom::Any)
}

fn change_login(
    file: &Path,
    home: Option<&Path>,
    login: TokenFrom,
    is_wanted: impl Fn(TokenFrom) -> bool,
) -> Result<(), EditError> {
    let setting = format!("login = {}", quoted(login.name()));
    let try_it = || {
        let old = Old::read(file, home)?;
        if !is_wanted(old.config.github.token) {
            return Ok(());
        }
        let mut wanted = old.config.clone();
        wanted.github.token = login;
        old.change(with_login(&old.text, &setting), &wanted, home)
    };
    try_it().map_err(|why| EditError {
        file: file.to_path_buf(),
        why,
        instead: format!("Set {setting} below [github]."),
    })
}

/// Lets an agent see the code in all of these folders, or changes nothing. A folder is a
/// path as the settings have it, with the home folder filled in. It can be missing right now.
/// `is_still` says whether the settings are as the user saw them before the yes. It gets
/// what they say once no other setup can change them, as the same folder can have another
/// repo by then.
pub fn allow_agent(
    file: &Path,
    home: Option<&Path>,
    folders: &[PathBuf],
    agent: &AgentEntry,
    is_still: impl FnOnce(&Config) -> bool,
) -> Result<Allowed, EditError> {
    let entry = render_agent(agent);
    let try_it = || {
        // Without settings there is no repo in them, and nothing to make a file for.
        if files::is_missing(file) {
            return Ok(Allowed::Gone);
        }
        let old = Old::read(file, home)?;
        let repos = paths_of_repos(&old.text, home);
        if folders.is_empty() || !folders.iter().all(|folder| repos.contains(folder)) {
            return Ok(Allowed::Gone);
        }
        if !is_still(&old.config) {
            return Ok(Allowed::Changed);
        }
        let (mut config, mut text) = (old.config.clone(), old.text.clone());
        for (at, path) in repos.iter().enumerate() {
            if !folders.contains(path) || !allow_in(&mut config, home, at, path, agent) {
                continue;
            }
            text = fitting(with_agent(&text, at, &entry), &config, home)?;
        }
        if text == old.text {
            return Ok(Allowed::Before);
        }
        old.write(&text).map(|()| Allowed::Now)
    };
    try_it().map_err(|why| {
        let folders: Vec<_> = folders.iter().map(|path| shorten(path, home)).collect();
        EditError {
            file: file.to_path_buf(),
            why,
            instead: format!(
                "Add {entry} to \"agents\" of the repo in {}, like this:\nagents = [{entry}]",
                folders.join(" and in ")
            ),
        }
    })
}

/// Saves the command that installs what the repo in this folder needs. A folder is a path as
/// for [`allow_agent`], but it has to be there. `seen` is the setup that the user saw in the
/// settings before the yes.
pub fn save_setup(
    file: &Path,
    home: Option<&Path>,
    folder: &Path,
    seen: Option<&str>,
    setup: &str,
) -> Result<SetupSaved, EditError> {
    let setting = format!("setup = {}", quoted(setup));
    let try_it = || {
        if files::is_missing(file) {
            return Ok(SetupSaved::Changed);
        }
        let old = Old::read(file, home)?;
        let mut repos = old.config.repos.iter().filter(|repo| repo.path == folder);
        let now = repos.next().map(|repo| repo.prepare.setup.as_deref());
        if now == Some(Some(setup)) {
            return Ok(SetupSaved::Yes);
        }
        let paths = paths_of_repos(&old.text, home);
        let at = paths.iter().position(|path| path == folder);
        let Some(at) = at.filter(|_| now == Some(seen)) else {
            return Ok(SetupSaved::Changed);
        };
        let mut wanted = old.config.clone();
        let mut repos = wanted.repos.iter_mut();
        if let Some(repo) = repos.find(|repo| repo.path == folder) {
            repo.prepare.setup = Some(setup.into());
        }
        old.change(with_setup(&old.text, at, &setting), &wanted, home)?;
        Ok(SetupSaved::Yes)
    };
    try_it().map_err(|why| EditError {
        file: file.to_path_buf(),
        why,
        instead: format!(
            "Give the repo in {} this line:\n{setting}",
            shorten(folder, home)
        ),
    })
}

/// In what the settings mean. `false` if they allow it already.
fn allow_in(
    config: &mut Config,
    home: Option<&Path>,
    at: usize,
    path: &Path,
    agent: &AgentEntry,
) -> bool {
    // These have an entry for each repo, also for one whose folder is missing.
    let project = config.ai.projects.get_mut(at);
    let mut allowed = project.iter().flat_map(|project| &project.agents);
    if allowed.any(|one| one.allows(agent)) {
        return false;
    }
    if let Some(project) = project {
        project.agents.push(agent.clone());
    }
    let there = config.repos.iter_mut().filter(|repo| repo.path == path);
    there.for_each(|repo| repo.agents.push(agent.clone()));
    let missing = config.missing_repos.iter_mut();
    let missing = missing.filter(|repo| expand_home(&repo.folder, home) == path);
    missing.for_each(|repo| repo.agents.push(agent.clone()));
    let unnamed = config.missing_folders.iter_mut();
    let unnamed = unnamed.filter(|one| expand_home(&one.folder, home) == path);
    unnamed.for_each(|one| one.agents.push(agent.clone()));
    true
}

fn render_agent(agent: &AgentEntry) -> String {
    match &agent.model {
        Some(model) => quoted(&format!("{}: {model}", agent.name)),
        None => quoted(&agent.name),
    }
}

/// Whether the settings have a repo in this folder, perhaps through a link.
pub fn has_repo(config: &Config, path: &Path) -> bool {
    let real = path.canonicalize();
    real.is_ok_and(|real| {
        let mut repos = config.repos.iter();
        repos.any(|repo| repo.path.canonicalize().is_ok_and(|path| path == real))
    })
}

/// Whether this account is there, with this board if one is wanted.
fn has(old: &JiraConfig, wanted: &JiraConfig) -> bool {
    let is_same = (&old.site, &old.email) == (&wanted.site, &wanted.email);
    is_same && (wanted.board.is_none() || old.board == wanted.board)
}

/// The settings as they are right now. No other setup changes them until this is gone.
struct Old {
    _lock: Option<File>,
    file: PathBuf,
    is_missing: bool,
    text: String,
    config: Config,
}

fn kind(error: &io::Error) -> String {
    error.kind().to_string()
}

impl Old {
    fn read(file: &Path, home: Option<&Path>) -> Result<Self, String> {
        let folder = |file: &Path| file.parent().unwrap_or(Path::new("/")).to_path_buf();
        let file = if files::is_missing(file) {
            create_private_dir(&folder(file)).map_err(|error| kind(&error))?;
            file.to_path_buf()
        } else {
            // A link has to stay one.
            file.canonicalize().map_err(|error| kind(&error))?
        };
        let lock = lock(&folder(&file))?;
        // Another setup may have made it by now.
        let is_missing = files::is_missing(&file);
        let text = if is_missing {
            String::new()
        } else {
            fs::read_to_string(&file).map_err(|error| kind(&error))?
        };
        let config = Config::parse(&text, home).map_err(|_| "it has a mistake")?;
        Ok(Self {
            _lock: lock,
            file,
            is_missing,
            text,
            config,
        })
    }

    fn change(
        &self,
        candidates: Vec<String>,
        wanted: &Config,
        home: Option<&Path>,
    ) -> Result<(), String> {
        self.write(&fitting(candidates, wanted, home)?)
    }

    fn write(&self, new: &str) -> Result<(), String> {
        if self.is_missing {
            return files::create(&self.file, new).map_err(|error| kind(&error));
        }
        let metadata = self.file.metadata().map_err(|error| kind(&error))?;
        if metadata.permissions().readonly() {
            return Err("it is read-only".into());
        }
        // In a folder of the user, even a file that only somebody else may write can be
        // replaced.
        let open = File::options().append(true).open(&self.file);
        open.map_err(|error| kind(&error))?;
        // An editor knows nothing of the lock.
        let is_same = || Ok(fs::read_to_string(&self.file)? == self.text);
        let replaced = files::replace_if(&self.file, new, is_same);
        if !replaced.map_err(|error| kind(&error))? {
            return Err("it was edited in the meantime".into());
        }
        Ok(())
    }
}

/// There are several ways to write a table. Only what reads as wanted counts.
fn fitting(
    candidates: Vec<String>,
    wanted: &Config,
    home: Option<&Path>,
) -> Result<String, String> {
    let is_right = |new: &String| Config::parse(new, home).is_ok_and(|new| is_same(&new, wanted));
    let new = candidates.into_iter().find(is_right);
    new.ok_or_else(|| "it was edited in the meantime, or is written in an unusual way".into())
}

/// Waits until no other setup changes a file in this folder. The lock is on the folder
/// itself, so no file is left behind. Some file systems have no locks, and there it
/// goes on without one.
fn lock(folder: &Path) -> Result<Option<File>, String> {
    let Ok(folder) = File::open(folder) else {
        return Ok(None);
    };
    for _ in 0..TRIES {
        match folder.try_lock() {
            Ok(()) => return Ok(Some(folder)),
            Err(TryLockError::WouldBlock) => sleep(TRY_PAUSE),
            Err(TryLockError::Error(_)) => return Ok(None),
        }
    }
    Err("another setup is changing it".into())
}

fn with_account(old: &Config, jira: &JiraConfig) -> Config {
    Config {
        jira: Some(jira.clone()),
        ..old.clone()
    }
}

/// The lines may move, but every setting has to be the wanted one.
fn is_same(new: &Config, wanted: &Config) -> bool {
    let key_lines = new.key_lines.clone();
    *new == Config {
        key_lines,
        ..wanted.clone()
    }
}

/// The text with a table at its end.
fn appended(text: &str, table: &str) -> String {
    let end = line_end(text);
    let gap = match text {
        "" => String::new(),
        text if text.ends_with('\n') => end.into(),
        _ => end.repeat(2),
    };
    format!("{text}{gap}{}", table.replace('\n', end))
}

fn line_end(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// The text with a repo at the end of a list such as `repos = []`, with and without a
/// comma before it.
fn in_list(text: &str, repo: &str) -> Vec<String> {
    let place = || {
        let document = DeTable::parse(text).ok()?;
        let list = document.get_ref().get("repos")?.span();
        text.get(list.clone())?
            .ends_with(']')
            .then_some(list.end - 1)
    };
    let Some(at) = place() else {
        return Vec::new();
    };
    let with = |comma: &str| inserted(text, at, &format!("{comma}{repo}"));
    vec![with(""), with(", ")]
}

/// The text with the account in different places.
fn candidates(text: &str, jira: &JiraConfig) -> Vec<String> {
    let Some(email) = place_of_email(text) else {
        return vec![appended(text, &render_jira(jira))];
    };
    let Some(board) = jira.board else {
        return Vec::new();
    };
    vec![
        with_line(text, &email, &format!("board = {board}")),
        with_line(text, &email, &format!("jira.board = {board}")),
        inserted(text, email.end, &format!(", board = {board}")),
    ]
}

/// The text with a line below the one that has `beside`, as far to the right.
fn with_line(text: &str, beside: &Range<usize>, setting: &str) -> String {
    let end = line_end(text);
    let line_start = text[..beside.start].rfind('\n').map_or(0, |at| at + 1);
    let line = &text[line_start..];
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    match text[beside.end..].find('\n') {
        Some(at) => inserted(
            text,
            beside.end + at + 1,
            &format!("{indent}{setting}{end}"),
        ),
        None => format!("{text}{end}{indent}{setting}"),
    }
}

/// Where each repo of the settings is, in their order.
fn paths_of_repos(text: &str, home: Option<&Path>) -> Vec<PathBuf> {
    let document = DeTable::parse(text).ok();
    let paths = document.as_ref().and_then(|document| {
        let repos = document.get_ref().get("repos")?.get_ref().as_array()?;
        let path = |repo: &Spanned<DeValue<'_>>| {
            let path = repo.get_ref().as_table()?.get("path")?.get_ref().as_str()?;
            Some(expand_home(path, home))
        };
        repos.iter().map(path).collect()
    });
    paths.unwrap_or_default()
}

/// The text with this setup for the repo at this place, in the place of the one before.
fn with_setup(text: &str, at: usize, setting: &str) -> Vec<String> {
    let find = || {
        let document = DeTable::parse(text).ok()?;
        let repos = document.get_ref().get("repos")?.get_ref().as_array()?;
        let repo = repos.get(at)?.get_ref().as_table()?;
        let name = repo.get_key_value("setup").map(|(name, _)| name.span());
        let before = name.zip(repo.get("setup").map(Spanned::span));
        Some((repo.get("path")?.span(), before))
    };
    match find() {
        Some((_, Some((name, value)))) => {
            vec![[&text[..name.start], setting, &text[value.end..]].concat()]
        }
        Some((path, None)) => beside_path(text, &path, setting),
        None => Vec::new(),
    }
}

/// The text with one more setting for the repo with this path.
fn beside_path(text: &str, path: &Range<usize>, setting: &str) -> Vec<String> {
    vec![
        with_line(text, path, setting),
        inserted(text, path.end, &format!(", {setting}")),
    ]
}

/// The text with one more agent for the repo at this place, as `[[repos]]` or in one piece.
fn with_agent(text: &str, at: usize, entry: &str) -> Vec<String> {
    let find = || {
        let document = DeTable::parse(text).ok()?;
        let repos = document.get_ref().get("repos")?.get_ref().as_array()?;
        let repo = repos.get(at)?.get_ref().as_table()?;
        let agents = repo.get("agents").and_then(|agents| {
            let last = agents.get_ref().as_array()?.last().map(Spanned::span);
            Some((agents.span(), last))
        });
        Some((repo.get("path")?.span(), agents))
    };
    let setting = format!("agents = [{entry}]");
    match find() {
        // A comma after the last one stays behind the new one.
        Some((_, Some((_, Some(last))))) => {
            vec![inserted(text, last.end, &format!(", {entry}"))]
        }
        Some((_, Some((list, None)))) => vec![inserted(text, list.end - 1, entry)],
        Some((path, None)) => beside_path(text, &path, &setting),
        None => Vec::new(),
    }
}

/// The text with this login for GitHub, in place of the one that is there.
fn with_login(text: &str, setting: &str) -> Vec<String> {
    let find = || {
        let document = DeTable::parse(text).ok()?;
        let github = document.get_ref().get("github")?;
        let table = github.get_ref().as_table()?;
        let login = table.get("login").map(Spanned::span);
        let other = table
            .values()
            .map(Spanned::span)
            .max_by_key(|span| span.end);
        Some((github.span(), login, other))
    };
    match find() {
        None => vec![appended(text, &format!("[github]\n{setting}\n"))],
        Some((_, Some(login), _)) => {
            let value = setting.trim_start_matches("login = ");
            vec![[&text[..login.start], value, &text[login.end..]].concat()]
        }
        Some((_, None, Some(other))) => vec![
            with_line(text, &other, setting),
            with_line(text, &other, &format!("github.{setting}")),
            inserted(text, other.end, &format!(", {setting}")),
        ],
        // An empty table. Its place is its header or its braces.
        Some((table, None, None)) => vec![
            with_line(text, &table, setting),
            inserted(text, table.end.saturating_sub(1), setting),
        ],
    }
}

fn place_of_email(text: &str) -> Option<Range<usize>> {
    let document = DeTable::parse(text).ok()?;
    let jira = document.get_ref().get("jira")?.get_ref().as_table()?;
    Some(jira.get("email")?.span())
}

fn inserted(text: &str, at: usize, new: &str) -> String {
    [&text[..at], new, &text[at..]].concat()
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
