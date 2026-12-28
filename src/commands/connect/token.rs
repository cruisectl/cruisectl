//! Where a token comes from, and where it is kept.

use std::io::{self, BufRead, Read};

use tokio::runtime::Runtime;
use zeroize::Zeroizing;

use super::super::{Context, name_of, say};
use super::{MOST_TRIES, Stop};
use crate::cli::Service;
use crate::config::JiraConfig;
use crate::config::setup::{AboutQuestion, SetupError, Wait, wait_for};
use crate::secrets::jira::{JiraToken, token_for};
use crate::secrets::{Reading, Secret, SecretError, from_env, or_variable, variable, within};

pub(super) const NONE: &str = "No token was given. Nothing was saved.";
pub(super) const NONE_YET: &str = "There is no token for your Jira account yet.";
const NEEDS_PIPE: &str = "--token-stdin needs a pipe, such as from a password manager. \
    To type the token, leave it out.";
const TOO_LONG: &str = "The first line of the input is too long for a token.";
const JIRA_TOKEN: &str = "Create one at \
    https://id.atlassian.com/manage-profile/security/api-tokens and paste it here. It is tested \
    first, and then kept in the keyring of your system, never in a file.";
const GITHUB_TOKEN: &str = "Make a classic token with the scopes repo and read:org at \
    https://github.com/settings/tokens and paste it here. It is tested first, and then kept in \
    the keyring of your system, never in a file.";
pub(super) const TYPE_IT: &str = "Please type or paste the token.";
/// Far more than any token has, in bytes.
const LONGEST_LINE: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Typed,
    Keyring,
    Variable,
}

pub(super) struct Token {
    pub secret: Secret,
    pub source: Source,
}

/// What the engine would find for this account.
pub(super) fn look(
    context: &Context,
    runtime: &Runtime,
    jira: &JiraConfig,
) -> Result<JiraToken, SecretError> {
    let reading = Reading::start(context.store.clone(), Service::Jira);
    let stored = runtime.block_on(reading.answer());
    token_for(jira, stored, context.env)
}

/// The same between two questions, where the user can stop waiting.
pub(super) fn look_or_stop(
    context: &mut Context,
    runtime: &Runtime,
    jira: &JiraConfig,
) -> Result<Result<JiraToken, SecretError>, SetupError> {
    let reading = Reading::start(context.store.clone(), Service::Jira);
    let answer = reading.answer();
    let stored = context.talk(|talk| wait_for(talk, runtime, Wait::Keyring, answer))?;
    Ok(token_for(jira, stored, context.env))
}

/// The token that was found, if the setup may use it, and otherwise why not.
/// `is_saved` if the account is in the settings already.
pub(super) fn choose(
    context: &mut Context,
    jira: &JiraConfig,
    found: Result<JiraToken, SecretError>,
    is_saved: bool,
) -> Result<Option<Token>, Stop> {
    let service = Service::Jira;
    let found = match found {
        Ok(found) => found,
        Err(error) => {
            // For a new account, saving the token says so.
            if is_saved {
                say(context, &or_variable(error, service))?;
            }
            return Ok(None);
        }
    };
    let variable = variable(service);
    Ok(match found {
        JiraToken::Stored(secret) => {
            let has_both = from_env(service, context.env).is_some();
            let other = format!(", not the one in {variable}");
            let other = if has_both { &*other } else { "" };
            say(context, &format!("Using the token in your keyring{other}."))?;
            let source = Source::Keyring;
            Some(Token { secret, source })
        }
        JiraToken::Variable(secret) => {
            if !(is_saved || may_use_variable(context, jira)?) {
                return Ok(None);
            }
            say(context, &format!("Using the token in {variable}."))?;
            let source = Source::Variable;
            Some(Token { secret, source })
        }
        JiraToken::Foreign => {
            say(
                context,
                "The token in your keyring belongs to another account.",
            )?;
            None
        }
        JiraToken::Missing => {
            if is_saved {
                say(context, NONE_YET)?;
            }
            None
        }
    })
}

/// The variable names no account, and what was typed may be a mistake.
fn may_use_variable(context: &mut Context, jira: &JiraConfig) -> Result<bool, Stop> {
    let JiraConfig { site, email, .. } = jira;
    let variable = variable(Service::Jira);
    let question = format!("Use the token in {variable} for {email} at {site}?");
    let answer = context.talk(|talk| talk.agree(&question));
    answer.map_err(no_answer)
}

fn no_answer(error: SetupError) -> Stop {
    match error {
        SetupError::Io(error) => Stop::Failed(cannot_read(&error)),
        error => error.into(),
    }
}

fn cannot_read(error: &io::Error) -> String {
    format!("Could not read the token: {}. Try again.", error.kind())
}

fn typed(context: &mut Context, service: Service) -> Result<Option<Secret>, Stop> {
    ask(context, service).map_err(no_answer)
}

/// Asks for a token without showing it. `None` if nothing was typed.
pub(super) fn ask(context: &mut Context, service: Service) -> Result<Option<Secret>, SetupError> {
    let question = format!("{} API token", name_of(service));
    let about = AboutQuestion::meaning(match service {
        Service::Jira => JIRA_TOKEN,
        Service::Github => GITHUB_TOKEN,
    });
    context.talk(|talk| {
        talk.explain(about);
        talk.secret(&question)
    })
}

/// Asks for the token for Jira until there is one, but not forever.
pub(super) fn insist(context: &mut Context) -> Result<Token, Stop> {
    for tries in 1..=MOST_TRIES {
        if let Some(secret) = typed(context, Service::Jira)? {
            let source = Source::Typed;
            return Ok(Token { secret, source });
        }
        if tries < MOST_TRIES {
            say(context, TYPE_IT)?;
        }
    }
    Err(Stop::Failed(NONE.to_string()))
}

/// The first line of the input, such as from a password manager.
fn from_pipe(context: &mut Context) -> Result<Secret, String> {
    if context.interactive {
        return Err(NEEDS_PIPE.to_string());
    }
    // It never has to grow, which would leave copies behind.
    let mut line = Zeroizing::new(String::with_capacity(LONGEST_LINE));
    let mut input = (&mut *context.input).take(LONGEST_LINE as u64);
    let read = input.read_line(&mut line);
    if read.map_err(|error| cannot_read(&error))? == LONGEST_LINE {
        return Err(TOO_LONG.to_string());
    }
    let token = line.trim();
    if token.is_empty() {
        return Err(NONE.to_string());
    }
    Ok(Secret::new(token))
}

/// Without a terminal, a token comes from the environment, or from a pipe if
/// that was asked for.
pub(super) fn new(
    context: &mut Context,
    service: Service,
    is_piped: bool,
) -> Result<Secret, String> {
    if is_piped {
        return from_pipe(context);
    }
    if context.interactive {
        return match typed(context, service) {
            Ok(Some(token)) => Ok(token),
            Ok(None) | Err(Stop::Skipped) => Err(NONE.to_string()),
            Err(Stop::Failed(why)) => Err(why),
        };
    }
    let (name, variable) = (name_of(service), variable(service));
    from_env(service, context.env).ok_or_else(|| {
        format!(
            "There is no terminal to type the {name} token. Log in from a terminal, \
             pipe the token into this with --token-stdin, or set {variable}."
        )
    })
}

/// `entry` is what the keyring keeps for this service.
pub(super) fn save(context: &mut Context, service: Service, entry: &Secret) -> Result<(), String> {
    let (store, entry) = (context.store.clone(), entry.clone());
    let saved = within(context.keyring_limit, move || store.set(service, &entry));
    saved.map_err(|error| or_variable(error, service))?;
    let name = name_of(service);
    say(context, &format!("Saved your {name} token in the keyring."))
}
