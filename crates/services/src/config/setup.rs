//! The questions of the setup, except for those that need Jira.

mod find;
mod suggest;
mod talk;
mod typed;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use find::find_repos_while;
pub use find::{FoundRepo, github_remote};
pub use suggest::{Gap, Suggested, SuggestedRepo, suggest};
pub use talk::{
    AboutQuestion, LeftTalk, Lines, SetupStep, StepEnd, Talk, TickOption, Ticked, Ticks, Wait,
    wait_for, wait_for_thread,
};
pub use typed::{typed_project, typed_repo, typed_site};

use super::edit::{Added, EditError, add_repo, close_login, has_repo};
use super::{Config, IssuesConfig, JiraConfig, expand_home, is_email};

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
    /// Where to look for repos first, if there is a screen to choose from them.
    pub started_in: Option<PathBuf>,
    /// Whether the question about the login of gh comes only after the repos. The engine takes
    /// that login as soon as there is a repo, unless the settings say something else by then.
    pub is_login_open: bool,
    /// Without Jira, a repo has no projects there.
    pub has_projects: bool,
}

const NO_AGENT_YET: &str = "No agent may see their code yet. List agents for a repo to allow them.";

/// Offers the repos of the usual folders, or asks for a folder. Saves each of the wanted
/// ones as soon as its projects are known.
/// `settings` are those of now, whose repos are left out. Returns whether one was saved.
pub fn add_repos(
    target: &Target,
    settings: &Config,
    talk: &mut dyn Talk,
) -> Result<bool, SetupError> {
    if talk.has_screen() {
        let suggested = match look_around(target, settings, talk) {
            Err(SetupError::Skipped) => {
                left_out(talk)?;
                return Ok(false);
            }
            suggested => suggested?,
        };
        if !suggested.is_empty() {
            return add_new(target, settings, suggested, talk);
        }
    }
    let found = ask_repos(talk, target.home, !settings.repos.is_empty())?;
    add_found(target, settings, &found, talk)
}

/// None of these is wanted before the user says so.
fn look_around(
    target: &Target,
    settings: &Config,
    talk: &mut dyn Talk,
) -> Result<Vec<NewRepo>, SetupError> {
    let home = target.home.map(Path::to_path_buf);
    let (started_in, settings) = (target.started_in.clone(), settings.clone());
    let looking = move |_: &dyn Fn() -> bool| suggest(started_in, home, &settings);
    let Suggested { repos, gap } = wait_for_thread(talk, Wait::Folders, looking)?;
    if let Some(gap) = gap {
        let next = "so there may be more repos. To find them, name their folder.";
        talk.say(&format!("{}, {next}", gap.text()))?;
    }
    let new = |SuggestedRepo {
                   path,
                   folder,
                   github,
               }| NewRepo {
        found: FoundRepo { path, github },
        short: Some(folder),
        is_wanted: false,
    };
    Ok(repos.into_iter().map(new).collect())
}

/// A repo that the settings don't have yet.
struct NewRepo {
    found: FoundRepo,
    /// Its path for the settings, or `None` if they can't hold that.
    short: Option<String>,
    is_wanted: bool,
}

impl NewRepo {
    fn new(found: &FoundRepo, home: Option<&Path>) -> Self {
        Self {
            found: found.clone(),
            short: name_in_settings(&found.path, home),
            is_wanted: true,
        }
    }
}

fn add_found(
    target: &Target,
    settings: &Config,
    found: &[FoundRepo],
    talk: &mut dyn Talk,
) -> Result<bool, SetupError> {
    let is_new = |repo: &&FoundRepo| !has_repo(settings, &repo.path);
    let new = found.iter().filter(is_new);
    let new: Vec<_> = new.map(|repo| NewRepo::new(repo, target.home)).collect();
    if new.is_empty() && !found.is_empty() {
        talk.say("All repos there are in your settings already.")?;
    }
    add_new(target, settings, new, talk)
}

fn add_new(
    target: &Target,
    settings: &Config,
    new: Vec<NewRepo>,
    talk: &mut dyn Talk,
) -> Result<bool, SetupError> {
    let mut has_added = false;
    for NewRepo { found, short, .. } in tick_repos(target.home, settings, new, talk)? {
        let path = &found.path;
        let Some(short) = short else {
            let short = shorten(path, target.home);
            talk.say(&format!(
                "{short} is left out, as its name isn't valid UTF-8. \
                 Rename the folder to add it."
            ))?;
            continue;
        };
        let projects = if target.has_projects {
            match ask_projects(talk, &short) {
                Err(SetupError::Skipped) => {
                    talk.say(&format!("{short} is left out."))?;
                    continue;
                }
                projects => projects?,
            }
        } else {
            String::new()
        };
        let projects = projects.split([',', ' ']).filter(|x| !x.is_empty());
        let projects: Vec<_> = projects.map(str::to_string).collect();
        if target.is_login_open {
            close_login(target.file, target.home)?;
        }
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
    // On a screen, the agents are asked for later.
    if has_added && !talk.has_screen() {
        talk.say(NO_AGENT_YET)?;
    }
    Ok(has_added)
}

fn ask_projects(talk: &mut dyn Talk, short: &str) -> Result<String, SetupError> {
    let question = format!("Jira projects for {short}, such as PAY, OPS");
    talk.explain(AboutQuestion {
        question: Some(question.clone()),
        meaning: "Their stories belong to this repo.".into(),
        skip: Some("Leave out this repo"),
        can_be_empty: true,
        ..AboutQuestion::default()
    });
    talk.ask(&format!("{question} (Enter for none)"), None)
}

/// Those of the repos that the user wants, also from folders that are named only now.
/// Those without a name for the settings stay, as the user has to hear of them.
fn tick_repos(
    home: Option<&Path>,
    settings: &Config,
    mut repos: Vec<NewRepo>,
    talk: &mut dyn Talk,
) -> Result<Vec<NewRepo>, SetupError> {
    let mut typed = String::new();
    while repos.iter().any(|repo| repo.short.is_some()) {
        let option = |repo: &NewRepo| {
            Some(TickOption {
                text: repo.short.clone()?,
                note: repo.found.github.clone(),
                is_ticked: repo.is_wanted,
            })
        };
        let options: Vec<_> = repos.iter().filter_map(option).collect();
        talk.explain(AboutQuestion {
            question: Some("Which repos do you want to add?".into()),
            meaning: "cruisectl reads their pull requests and builds. No agent may see their \
                      code yet."
                .into(),
            ..AboutQuestion::default()
        });
        let ticked = talk.tick_or_name(&Ticks {
            question: "Repos to add",
            options: &options,
            noun: "repo",
            other: "Another folder",
            typed: &typed,
        });
        let Ticked { places, named } = match ticked {
            Err(SetupError::Skipped) => Ticked {
                places: Vec::new(),
                named: None,
            },
            ticked => ticked?,
        };
        // Nobody can take the tick from the others.
        let named_ones = repos.iter_mut().filter(|repo| repo.short.is_some());
        for (at, repo) in named_ones.enumerate() {
            repo.is_wanted = places.contains(&at);
        }
        let Some(folder) = named else {
            repos.retain(|repo| repo.is_wanted);
            break;
        };
        typed = match search(talk, Wait::OtherFolder, &folder, home) {
            // The list is still there to go on with.
            Err(SetupError::Skipped) => kept_folder(folder),
            Err(error) => return Err(error),
            Ok(Ok(found)) => {
                let is_known = |repo: &FoundRepo| {
                    has_repo(settings, &repo.path)
                        || repos.iter().any(|known| known.found.path == repo.path)
                };
                let more: Vec<_> = found.iter().filter(|repo| !is_known(repo)).collect();
                if more.is_empty() {
                    talk.say("No other GitHub repos found there.")?;
                }
                repos.extend(more.into_iter().map(|repo| NewRepo::new(repo, home)));
                String::new()
            }
            Ok(Err(why)) => {
                talk.say(why)?;
                kept_folder(folder)
            }
        };
    }
    Ok(repos)
}

/// Asks for the site and the email. Enter takes the one from `before`.
pub fn ask_account(
    talk: &mut dyn Talk,
    before: Option<&JiraConfig>,
) -> Result<JiraConfig, SetupError> {
    let site = loop {
        let question = "Your Jira site, such as example.atlassian.net";
        talk.explain(AboutQuestion::meaning(
            "You can paste the address that your browser shows when Jira is open.",
        ));
        let site = talk.ask(question, before.map(|jira| &*jira.site))?;
        if let Some(site) = typed_site(&site) {
            break site;
        }
        // Not what was typed: it could be a token.
        talk.say(
            "This isn't a site in Jira Cloud. The address of one has a name before \
             .atlassian.net, like example.atlassian.net. A Jira on a server of its own doesn't \
             work with cruisectl.",
        )?;
    };
    let mut typed = String::new();
    let email = loop {
        talk.explain(AboutQuestion {
            meaning: "It's the one that you log in to Jira with.".into(),
            typed,
            ..AboutQuestion::default()
        });
        let email = talk.ask("Your Jira email", before.map(|jira| &*jira.email))?;
        if is_email(&email) {
            break email;
        }
        // Without this sign it could be a token.
        typed = if email.contains('@') {
            email
        } else {
            String::new()
        };
        talk.say("Please type your email, like alex@example.com.")?;
    };
    Ok(JiraConfig {
        site,
        email,
        board: None,
    })
}

/// For a question that needs no answer.
pub fn can_skip(question: &str) -> String {
    format!("{question} (Enter to skip)")
}

fn ask_repos(
    talk: &mut dyn Talk,
    home: Option<&Path>,
    has_some: bool,
) -> Result<Vec<FoundRepo>, SetupError> {
    let which = if has_some { "more" } else { "your" };
    let question = format!("Folder to search for {which} repos, such as ~/work");
    let mut typed = String::new();
    let found = loop {
        talk.explain(AboutQuestion {
            question: Some(question.clone()),
            meaning: "cruisectl looks for repos there that are on GitHub, and changes nothing."
                .into(),
            typed,
            can_be_empty: true,
            ..AboutQuestion::default()
        });
        let answer = match talk.ask(&can_skip(&question), None) {
            Err(SetupError::Skipped) => String::new(),
            answer => answer?,
        };
        if answer.is_empty() {
            return left_out(talk);
        }
        match search(talk, Wait::Folders, &answer, home) {
            Err(SetupError::Skipped) => return left_out(talk),
            Err(error) => return Err(error),
            Ok(Ok(found)) => break found,
            Ok(Err(why)) => talk.say(why)?,
        }
        typed = kept_folder(answer);
    };
    if found.is_empty() {
        talk.say("No GitHub repos found there. You can add [[repos]] to the file later.")?;
    }
    Ok(found)
}

fn left_out(talk: &mut dyn Talk) -> Result<Vec<FoundRepo>, SetupError> {
    talk.say("You can add [[repos]] to the file later.")?;
    Ok(Vec::new())
}

/// What was typed for a folder, if it looks like one. The token was asked for just before,
/// so it could have been pasted again.
fn kept_folder(typed: String) -> String {
    if typed.starts_with(['/', '~', '.']) {
        typed
    } else {
        String::new()
    }
}

type Search = Result<Vec<FoundRepo>, &'static str>;

/// The repos in the folder that was typed, or why it can't be searched. A folder on another
/// computer can take long, or never answer.
fn search(
    talk: &mut dyn Talk,
    wait: Wait,
    typed: &str,
    home: Option<&Path>,
) -> Result<Search, SetupError> {
    let folder = expand_home(typed, home);
    let searching = move |is_wanted: &dyn Fn() -> bool| search_in(folder, is_wanted);
    Ok(wait_for_thread(talk, wait, searching)??)
}

fn search_in(folder: PathBuf, is_wanted: &dyn Fn() -> bool) -> io::Result<Search> {
    if !folder.is_dir() {
        return Ok(Err("That is not a folder. Try another one."));
    }
    if fs::read_dir(&folder).is_err() {
        return Ok(Err(
            "Could not read that folder. Check its permissions or try another one.",
        ));
    }
    let folder = std::path::absolute(folder)?;
    Ok(Ok(find_repos_while(&folder, SEARCH_DEPTH, is_wanted)))
}

/// `None` if the settings can't hold this path, as they are UTF-8.
fn name_in_settings(path: &Path, home: Option<&Path>) -> Option<String> {
    let short = shorten(path, home);
    (expand_home(&short, home) == path).then_some(short)
}

pub fn shorten(path: &Path, home: Option<&Path>) -> String {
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

pub(super) fn render_issues(IssuesConfig { repos, project }: &IssuesConfig) -> String {
    let project = project.as_ref().map(|name| quoted(name));
    let project = project.map(|name| format!("project = {name}\n"));
    let (repos, project) = (quoted_list(repos), project.unwrap_or_default());
    format!("[issues]\nrepos = {repos}\n{project}")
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
