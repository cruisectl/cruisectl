//! Connects the accounts of the user. A token is tested before anything is
//! saved.

mod board;
mod github;
mod token;

use std::io;

use tokio::runtime::Runtime;

use super::background::{Told, ask, runtime, tell_of_login};
use super::{Context, say};
use crate::cli::Service;
use crate::config::edit::complete;
use crate::config::setup::{SetupError, Target, add_repos, ask_account};
use crate::config::{Config, JiraConfig, TokenFrom, explain};
use crate::domain::Person;
use crate::files;
use crate::files::is_missing;
use crate::jira::{Client, connect_over};
use crate::paths::{Paths, create_private_dir};
use crate::ports::{LoginProblem, PortError};
use crate::secrets::jira::entry;
use crate::secrets::{Secret, variable};
use board::{NoBoard, pick_board};
use token::{Source, Token};

/// Too many wrong logins block an account.
const MOST_TRIES: usize = 3;
const INTRO: &str = "This connects your Jira account. To look around first: cruisectl --demo\n\
    You need an API token from https://id.atlassian.com/manage-profile/security/api-tokens\n";

const NO_TOKEN_SAVED: &str = "Your Jira token is not saved.";

/// This file beside the data says that the user doesn't want to be asked.
const NOT_NOW: &str = "jira-not-now";

/// A token that Jira accepted.
struct Accepted {
    jira: JiraConfig,
    client: Client,
    token: Token,
}

/// What the settings of now lack for Jira.
struct Now {
    is_new: bool,
    account: Option<JiraConfig>,
    has_board: bool,
    has_repos: bool,
}

impl Now {
    fn read(context: &Context) -> Result<Self, String> {
        let is_new = is_missing(&context.paths.config_file);
        let config = current(context)?;
        Ok(Self {
            is_new,
            has_board: config
                .jira
                .as_ref()
                .is_some_and(|jira| jira.board.is_some()),
            account: config.jira,
            has_repos: !config.repos.is_empty(),
        })
    }
}

/// Goes on where the last setup stopped: each step is saved as soon as it works.
pub(super) fn set_up(context: &mut Context) -> Result<(), String> {
    let now = Now::read(context)?;
    if now.has_board {
        let flags = &context.flags;
        let jira = "Your settings have a Jira board already. For a new token, run:";
        say(context, &format!("{jira} cruisectl login jira{flags}"))?;
        // There can always be more repos, but nothing has to be asked.
        if context.interactive {
            ask_repos(context, true)?;
        }
        return github::set_up(context);
    }
    add_jira(context, &now, true)?;
    github::set_up(context)?;
    let flags = &context.flags;
    let next = format!("Jira is connected. To see your board, run: cruisectl{flags}");
    say(context, &next)
}

/// Asks for the account and the board as far as they are missing, tests them, and then
/// asks for repos.
fn add_jira(context: &mut Context, now: &Now, wants_repos: bool) -> Result<(), String> {
    let known = now.account.as_ref();
    if !context.interactive {
        return Err(needs_terminal(context, known.is_some()));
    }
    if now.is_new {
        say(context, INTRO)?;
    }
    let runtime = runtime()?;
    let accepted = connect(context, &runtime, known)?;
    let has_token = save_account(context, &accepted, known.is_some())?;
    let board = pick_board(context, &runtime, &accepted.client);
    let board = board.map_err(|error| without_board(error, has_token, &context.flags))?;
    let jira = JiraConfig {
        board: Some(board),
        ..accepted.jira
    };
    save_settings(context, &jira)?;
    say(context, "Saved your board.")?;
    let told = tell_of_login(context, Service::Jira)?;
    if accepted.token.source == Source::Variable && matches!(told, Told::Engine(_)) {
        // It has the environment of its own start.
        let (variable, flags) = (variable(Service::Jira), &context.flags);
        let note = format!(
            "The running engine only has {variable} if it was started with it. \
             If not, run: cruisectl stop{flags}"
        );
        say(context, &note)?;
    }
    if wants_repos {
        ask_repos(context, has_token)?;
    }
    if has_token {
        return Ok(());
    }
    let (variable, flags) = (variable(Service::Jira), &context.flags);
    Err(format!(
        "{NO_TOKEN_SAVED} Without a keyring, set {variable}. With one, run: \
         cruisectl login jira{flags}"
    ))
}

/// Saves what was just typed, and says whether the token is where the engine finds it.
/// Without a keyring the setup goes on, as the user can set the variable later.
fn save_account(
    context: &mut Context,
    accepted: &Accepted,
    is_saved: bool,
) -> Result<bool, String> {
    let Token { secret, source } = &accepted.token;
    let is_typed = *source == Source::Typed;
    if !is_saved {
        save_settings(context, &accepted.jira).map_err(|error| {
            let token = if is_typed { NO_TOKEN_SAVED } else { "" };
            format!("{token} {error}").trim_start().to_string()
        })?;
        let file = context.paths.config_file.display();
        say(context, &format!("Saved your settings to {file}"))?;
    }
    if !is_typed {
        return Ok(true);
    }
    let entry = entry(&accepted.jira, secret);
    let Err(error) = token::save(context, Service::Jira, &entry) else {
        return Ok(true);
    };
    say(context, &error)?;
    Ok(false)
}

fn save_settings(context: &Context, jira: &JiraConfig) -> Result<(), String> {
    let saved = complete(&context.paths.config_file, context.home, jira);
    saved.map_err(|error| then_go_on(&error.to_string(), &context.flags))
}

/// For an error that ends with lines for the settings.
fn then_go_on(error: &str, flags: &str) -> String {
    format!("{error}\n\nThen run: cruisectl setup{flags}")
}

/// Says what is saved and what is left. A text of Jira comes last, as it can end with a
/// command.
fn without_board(error: NoBoard, has_token: bool, flags: &str) -> String {
    let saved = if has_token {
        "Your Jira account is saved, but not your board."
    } else {
        "Your Jira site and email are saved, but not the token and your board."
    };
    match error {
        NoBoard::Setup(error) => {
            format!("{error} {saved} To go on, run: cruisectl setup{flags}")
        }
        NoBoard::Jira(error) => {
            let error = error.in_profile(flags);
            format!("{saved} To go on, run cruisectl setup{flags} again. {error}")
        }
    }
}

/// Asks for repos, and saves each one at once.
fn ask_repos(context: &mut Context, has_token: bool) -> Result<(), String> {
    let settings = current(context)?;
    let target = Target {
        file: &context.paths.config_file,
        home: context.home,
    };
    let Err(error) = add_repos(&target, &settings, &mut context.talk()) else {
        return Ok(());
    };
    let flags = &context.flags;
    if let SetupError::Edit(error) = error {
        return Err(then_go_on(&error.to_string(), flags));
    }
    let count = current(context).map_or(0, |settings| settings.repos.len());
    let (repos, more) = match count {
        0 => (" and your board", ""),
        1 => (", your board and 1 repo", "more "),
        _ => (&*format!(", your board and {count} repos"), "more "),
    };
    let token = if has_token { "" } else { " The token isn't." };
    Err(format!(
        "{error} Your Jira account{repos} are saved.{token} \
         To add {more}repos, run: cruisectl setup{flags}"
    ))
}

/// The settings of now, or the usual ones without a file.
fn current(context: &Context) -> Result<Config, String> {
    if is_missing(&context.paths.config_file) {
        return Ok(Config::default());
    }
    load(context)
}

fn load(context: &Context) -> Result<Config, String> {
    let file = &context.paths.config_file;
    Config::load_at(file, context.home).map_err(|problems| explain(file, &problems, &context.flags))
}

fn needs_terminal(context: &Context, has_account: bool) -> String {
    let missing = if has_account {
        "your Jira board"
    } else {
        "your Jira site, email, token and board"
    };
    let flags = &context.flags;
    format!("Setup has to ask for {missing}. In a terminal, run: cruisectl setup{flags}")
}

/// Logs in with what is known, and asks for the rest. A typing mistake can be
/// corrected.
fn connect(
    context: &mut Context,
    runtime: &Runtime,
    known: Option<&JiraConfig>,
) -> Result<Accepted, String> {
    let mut before = None;
    for tries in 1..=MOST_TRIES {
        let jira = match known {
            Some(jira) => jira.clone(),
            None => ask_account(&mut context.talk(), before.as_ref())
                .map_err(|error| format!("{error} Nothing was written."))?,
        };
        let found = if tries == 1 {
            token::find(context, runtime, &jira, known.is_some())?
        } else {
            None
        };
        let Token { secret, source } = match found {
            Some(token) => token,
            None => token::insist(context)?,
        };
        let error = match log_in(context, runtime, &jira, &secret) {
            Ok((client, me)) => {
                say(context, &format!("Logged in as {}.", me.name))?;
                return Ok(Accepted {
                    jira,
                    client,
                    token: Token { secret, source },
                });
            }
            Err(error) => error,
        };
        if tries == MOST_TRIES || !may_be_a_mistake(&error, known.is_some()) {
            return Err(nothing_saved(error, &context.flags));
        }
        let error = error.in_profile(&context.flags);
        say(context, &format!("{error}\n\nYou can try again here.\n"))?;
        before = Some(jira);
    }
    Err(token::NONE.to_string())
}

/// Whether other answers could help.
fn may_be_a_mistake(error: &PortError, has_account: bool) -> bool {
    match error {
        PortError::Login { problem, .. } => {
            matches!(problem, LoginProblem::Rejected | LoginProblem::MissingScope)
        }
        // Such as a site that doesn't exist.
        PortError::Refused(_) => !has_account,
        _ => false,
    }
}

/// The text comes last, as it can end with a command.
fn nothing_saved(error: PortError, flags: &str) -> String {
    format!("Nothing was saved. {}", error.in_profile(flags))
}

fn log_in(
    context: &mut Context,
    runtime: &Runtime,
    jira: &JiraConfig,
    token: &Secret,
) -> Result<(Client, Person), PortError> {
    // It only informs, so a failure does not matter.
    let _ = say(context, "Asking Jira...");
    let web = (context.web)()?;
    runtime.block_on(connect_over(web, &jira.site, &jira.email, token))
}

/// Replaces the token of a service, but only by one that works.
pub(super) fn login(
    context: &mut Context,
    service: Service,
    from_pipe: bool,
) -> Result<(), String> {
    match service {
        Service::Jira => login_to_jira(context, from_pipe),
        Service::Github => github::login(context, from_pipe),
    }
}

/// Whether the settings let cruisectl use the login of gh. Unreadable ones don't
/// say that they don't.
pub(super) fn uses_gh(context: &Context) -> bool {
    load(context).map_or(true, |config| config.github.token != TokenFrom::Own)
}

fn login_to_jira(context: &mut Context, from_pipe: bool) -> Result<(), String> {
    let jira = account(context)?;
    let token = token::new(context, Service::Jira, from_pipe)?;
    let runtime = runtime()?;
    let accepted = log_in(context, &runtime, &jira, &token);
    let (_, me) = accepted.map_err(|error| nothing_saved(error, &context.flags))?;
    say(context, &format!("Logged in as {}.", me.name))?;
    token::save(context, Service::Jira, &entry(&jira, &token))?;
    tell_of_login(context, Service::Jira)?;
    if jira.board.is_none() {
        let flags = &context.flags;
        let next = format!("To choose your board, run: cruisectl setup{flags}");
        say(context, &next)?;
    }
    Ok(())
}

fn account(context: &Context) -> Result<JiraConfig, String> {
    let file = &context.paths.config_file;
    let jira = if is_missing(file) {
        None
    } else {
        load(context)?.jira
    };
    let flags = &context.flags;
    jira.ok_or_else(|| {
        format!("Your settings have no Jira account yet. To add it, run: cruisectl setup{flags}")
    })
}

/// Offers to add what the settings lack, before the UI opens. After a no, the
/// Jira screens say how to do it. A missing token is none of it: only the engine
/// asks the keyring at a start.
pub(super) fn offer(context: &mut Context, config: &Config) -> Result<(), String> {
    let question = match &config.jira {
        None => "Jira isn't connected yet. Connect it now? [Y/n] ",
        Some(jira) if jira.board.is_none() => {
            "Your settings have no Jira board yet. Choose it now? [Y/n] "
        }
        Some(_) => return Ok(()),
    };
    if context.paths.data_dir.join(NOT_NOW).exists() {
        return Ok(());
    }
    let answer = ask(context, question)
        .map_err(|error| format!("Could not read the answer: {}. Try again.", error.kind()))?;
    // Without a line end, the input is over.
    let is_yes = ["", "y", "yes"].contains(&answer.trim().to_lowercase().as_str());
    if !answer.is_empty() && is_yes {
        let now = Now::read(context)?;
        if now.has_board {
            // Another window was faster.
            return Ok(());
        }
        // Whoever has repos only wants what was offered.
        return add_jira(context, &now, !now.has_repos);
    }
    if let Err(error) = remember_no(context.paths) {
        let note = "Could not remember that, so the next start asks again";
        say(context, &format!("{note}: {}.", error.kind()))?;
    }
    Ok(())
}

fn remember_no(paths: &Paths) -> io::Result<()> {
    create_private_dir(&paths.data_dir)?;
    files::replace(&paths.data_dir.join(NOT_NOW), "")
}

#[cfg(test)]
mod tests;
