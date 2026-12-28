//! The questions of the setup, except for those that need Jira.

mod find;
mod suggest;
mod talk;

use std::fs;
use std::io;
use std::path::Path;

pub use find::{FoundRepo, find_repos, github_remote};
pub use suggest::{Gap, Installed, Suggested, SuggestedRepo, suggest};
pub use talk::{Lines, Talk, Wait, wait_for};

use super::edit::{Added, EditError, add_repo, has_repo};
use super::{Config, JiraConfig, cloud_site, expand_home, is_email};

const SEARCH_DEPTH: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    /// Only the caller knows what is saved by then.
    #[error("Setup was cancelled.")]
    Cancelled,
    /// The user wants to go on without the step of this question.
    #[error("This step was left out.")]
    Skipped,
    #[error("Setup failed: {0}. Try again.")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Edit(#[from] EditError),
}

/// Where the settings are.
pub struct Target<'a> {
    pub file: &'a Path,
    pub home: Option<&'a Path>,
}

/// Asks for a folder and saves each of its repos as soon as its projects are known.
/// `settings` are those of now, whose repos are left out. Returns whether one was saved.
pub fn add_repos(
    target: &Target,
    settings: &Config,
    talk: &mut dyn Talk,
) -> Result<bool, SetupError> {
    let found = ask_repos(talk, target.home, !settings.repos.is_empty())?;
    add_found(target, settings, &found, talk)
}

fn add_found(
    target: &Target,
    settings: &Config,
    found: &[FoundRepo],
    talk: &mut dyn Talk,
) -> Result<bool, SetupError> {
    let is_new = |repo: &&FoundRepo| !has_repo(settings, &repo.path);
    let new: Vec<_> = found.iter().filter(is_new).collect();
    if new.is_empty() && !found.is_empty() {
        talk.say("All repos there are in your settings already.")?;
    }
    let name = |repo: &&FoundRepo| name_in_settings(&repo.path, target.home);
    let named: Vec<_> = new.iter().map(name).collect();
    let ticked = tick_repos(talk, named.iter().flatten().cloned().collect())?;
    let mut has_added = false;
    for (FoundRepo { path, .. }, named) in new.into_iter().zip(named) {
        let Some(short) = named else {
            let short = shorten(path, target.home);
            talk.say(&format!(
                "{short} is left out, as its name isn't valid UTF-8. \
                 Rename the folder to add it."
            ))?;
            continue;
        };
        if !ticked.contains(&short) {
            continue;
        }
        let question = format!("Jira projects for {short}, such as PAY, OPS (Enter for none)");
        let projects = if settings.issues.is_some() {
            String::new()
        } else {
            match talk.ask(&question, None) {
                Err(SetupError::Skipped) => {
                    talk.say(&format!("{short} is left out."))?;
                    continue;
                }
                projects => projects?,
            }
        };
        let projects = projects.split([',', ' ']).filter(|x| !x.is_empty());
        let projects: Vec<_> = projects.map(str::to_string).collect();
        let said = match add_repo(target.file, target.home, path, &projects)? {
            Added::Now => {
                has_added = true;
                "is saved"
            }
            Added::Before => "is in your settings already",
            Added::Gone => "is left out, as its folder isn't found any more",
        };
        talk.say(&format!("{short} {said}."))?;
    }
    if has_added {
        talk.say("No agent may see their code yet. List agents for a repo to allow them.")?;
    }
    Ok(has_added)
}

/// Those of the repos that the user wants.
fn tick_repos(talk: &mut dyn Talk, mut repos: Vec<String>) -> Result<Vec<String>, SetupError> {
    if repos.is_empty() {
        return Ok(repos);
    }
    let ticked = match talk.tick("Repos to add", &repos, true) {
        Err(SetupError::Skipped) => Vec::new(),
        ticked => ticked?,
    };
    let mut at = 0..;
    repos.retain(|_| at.next().is_some_and(|at| ticked.contains(&at)));
    Ok(repos)
}

/// Asks for the site and the email. Enter takes the one from `before`.
pub fn ask_account(
    talk: &mut dyn Talk,
    before: Option<&JiraConfig>,
) -> Result<JiraConfig, SetupError> {
    let site = loop {
        let question = "Your Jira site, such as example.atlassian.net";
        let site = talk.ask(question, before.map(|jira| &*jira.site))?;
        if let Some(site) = cloud_site(&site) {
            break site;
        }
        // Not what was typed: it could be a token.
        talk.say(
            "Type the address of your site in Jira Cloud, like example.atlassian.net. \
             It's what your browser shows after https:// when Jira is open.",
        )?;
    };
    let email = loop {
        let email = talk.ask("Your Jira email", before.map(|jira| &*jira.email))?;
        if is_email(&email) {
            break email;
        }
        talk.say("Please type your email, like alex@example.com.")?;
    };
    Ok(JiraConfig {
        site,
        email,
        board: None,
    })
}

fn ask_repos(
    talk: &mut dyn Talk,
    home: Option<&Path>,
    has_some: bool,
) -> Result<Vec<FoundRepo>, SetupError> {
    let which = if has_some { "more" } else { "your" };
    let folder = loop {
        let question =
            format!("Folder to search for {which} repos, such as ~/work (Enter to skip)");
        let answer = match talk.ask(&question, None) {
            Err(SetupError::Skipped) => String::new(),
            answer => answer?,
        };
        if answer.is_empty() {
            talk.say("You can add [[repos]] to the file later.")?;
            return Ok(Vec::new());
        }
        let folder = expand_home(&answer, home);
        if !folder.is_dir() {
            talk.say("That is not a folder. Try another one.")?;
        } else if fs::read_dir(&folder).is_err() {
            talk.say("Could not read that folder. Check its permissions or try another one.")?;
        } else {
            break std::path::absolute(folder)?;
        }
    };
    let found = find_repos(&folder, SEARCH_DEPTH);
    if found.is_empty() {
        talk.say("No GitHub repos found there. You can add [[repos]] to the file later.")?;
    }
    Ok(found)
}

/// `None` if the settings can't hold this path, as they are UTF-8.
fn name_in_settings(path: &Path, home: Option<&Path>) -> Option<String> {
    let short = shorten(path, home);
    (expand_home(&short, home) == path).then_some(short)
}

pub(super) fn shorten(path: &Path, home: Option<&Path>) -> String {
    let inside = home.and_then(|home| path.strip_prefix(home).ok());
    match inside {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

pub(super) fn quoted(text: &str) -> String {
    toml::Value::String(text.to_string()).to_string()
}

pub(super) fn render_jira(jira: &JiraConfig) -> String {
    let (site, email) = (quoted(&jira.site), quoted(&jira.email));
    let board = jira.board.map(|board| format!("board = {board}\n"));
    let board = board.unwrap_or_default();
    format!("[jira]\nsite = {site}\nemail = {email}\n{board}")
}

pub(super) fn render_repo(path: &str, projects: &[String]) -> String {
    let (path, projects) = (quoted(path), quoted_list(projects));
    format!(
        "[[repos]]\npath = {path}\njira_projects = {projects}\n\
         agents = []   # empty: no agent may see this code\n\
         # AI programs may still write stories, after you agreed. They never see your code.\n\
         # programs = [] under [ai] turns this off.\n",
    )
}

/// The same for settings that have their repos in one list.
pub(super) fn render_repo_in_list(path: &str, projects: &[String]) -> String {
    let (path, projects) = (quoted(path), quoted_list(projects));
    format!("{{ path = {path}, jira_projects = {projects}, agents = [] }}")
}

fn quoted_list(texts: &[String]) -> String {
    let texts: Vec<_> = texts.iter().map(|text| quoted(text)).collect();
    format!("[{}]", texts.join(", "))
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
