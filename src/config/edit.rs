//! Saves an account or a repo in the settings, and leaves all the rest as it is.

use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use toml::de::DeTable;

use super::setup::{render_jira, render_repo, render_repo_in_list, shorten};
use super::{Config, JiraConfig};
use crate::files;
use crate::paths::create_private_dir;

/// Names the lines too, so that the user can add them.
#[derive(Debug, thiserror::Error)]
#[error(
    "Could not change {}: {why}. Make sure that it has these lines:\n{lines}",
    file.display()
)]
pub struct EditError {
    file: PathBuf,
    why: String,
    lines: String,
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
        lines: render_jira(jira).trim_end().to_string(),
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
        lines: table.trim_end().to_string(),
    })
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

/// The settings as they are right now.
struct Old {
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
        let is_missing = files::is_missing(file);
        let (file, text) = if is_missing {
            (file.to_path_buf(), String::new())
        } else {
            // A link has to stay one.
            let file = file.canonicalize().map_err(|error| kind(&error))?;
            let text = fs::read_to_string(&file).map_err(|error| kind(&error))?;
            (file, text)
        };
        let config = Config::parse(&text, home).map_err(|_| "it has a mistake")?;
        Ok(Self {
            file,
            is_missing,
            text,
            config,
        })
    }

    /// There are several ways to write a table. Only what reads as wanted counts.
    fn change(
        &self,
        candidates: Vec<String>,
        wanted: &Config,
        home: Option<&Path>,
    ) -> Result<(), String> {
        let is_right =
            |new: &String| Config::parse(new, home).is_ok_and(|new| is_same(&new, wanted));
        let new = candidates.into_iter().find(is_right);
        let new = new.ok_or("it was edited in the meantime, or is written in an unusual way")?;
        if self.is_missing {
            let folder = self.file.parent().unwrap_or(Path::new("/"));
            create_private_dir(folder).map_err(|error| kind(&error))?;
            return files::create(&self.file, &new).map_err(|error| kind(&error));
        }
        let metadata = self.file.metadata().map_err(|error| kind(&error))?;
        if metadata.permissions().readonly() {
            return Err("it is read-only".into());
        }
        // Looking at the folders of all repos can take a while.
        if fs::read_to_string(&self.file).map_err(|error| kind(&error))? != self.text {
            return Err("it was edited in the meantime".into());
        }
        files::replace(&self.file, &new).map_err(|error| kind(&error))
    }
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
    let end = line_end(text);
    let line_start = text[..email.start].rfind('\n').map_or(0, |at| at + 1);
    let line = &text[line_start..];
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let in_a_line = |setting: &str| {
        let setting = format!("{indent}{setting} = {board}");
        match text[email.end..].find('\n') {
            Some(at) => inserted(text, email.end + at + 1, &(setting + end)),
            None => format!("{text}{end}{setting}"),
        }
    };
    vec![
        in_a_line("board"),
        in_a_line("jira.board"),
        inserted(text, email.end, &format!(", board = {board}")),
    ]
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
