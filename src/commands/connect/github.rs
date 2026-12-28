//! Connects GitHub, with the login of gh or with a token of the user.

use std::fs;
use std::path::Path;

use serde::de::IgnoredAny;
use tokio::runtime::Runtime;

use super::super::background::{runtime, tell_of_login};
use super::super::{Context, is_missing, say};
use super::{Reached, begin, count_of, end, load, nothing_saved, saved_so_far, token};
use crate::cli::Service;
use crate::config::setup::{SetupError, SetupStep, StepEnd, Wait, wait_for};
use crate::config::{GitHubConfig, TokenFrom};
use crate::engine::github_account::{Ways, repos_on_github};
use crate::engine::log::Hidden;
use crate::github::{Connected, Failed, Reader, Source, Wanted};
use crate::ports::PortError;
use crate::secrets::github::entry;
use crate::secrets::{Reading, Secret};

/// Saves a token, but only one that works and belongs to the right person.
pub(super) fn login(context: &mut Context, from_pipe: bool) -> Result<(), String> {
    let github = if is_missing(&context.paths.config_file) {
        GitHubConfig::default()
    } else {
        load(context)?.github
    };
    let token = token::new(context, Service::Github, from_pipe)?;
    let runtime = runtime()?;
    let accepted = log_in(
        context,
        &runtime,
        &github,
        TokenFrom::Own,
        Some(token.clone()),
    );
    let accepted = accepted.map_err(|error| nothing_saved(error.into(), &context.flags))?;
    say(context, &format!("Logged in as {}.", accepted.me.name))?;
    warn(context, &accepted)?;
    token::save(context, Service::Github, &entry(&github.host, &token))?;
    tell_of_login(context, Service::Github)?;
    if github.token == TokenFrom::Own {
        return Ok(());
    }
    // The engine does the same, so the user learns now what it will use.
    let first = log_in(context, &runtime, &github, github.token, Some(token));
    let why = match first {
        Ok(first) if first.source == Source::Own => return Ok(()),
        Ok(first) => format!(
            "gh is logged in as {}, and cruisectl uses that first.",
            first.me.name
        ),
        Err(error) => format!("cruisectl asks gh first, and that doesn't work: {error}"),
    };
    let file = &context.paths.config_file;
    let how = if has_table(file) {
        format!("set login = \"own\" below [github] in {}", file.display())
    } else {
        let file = file.display();
        format!("add this to {file}:\n[github]\nlogin = \"own\"")
    };
    let next = format!(
        "{why}\nTo use your token instead, {how}\n\
         If cruisectl is running, sync once with :sync after that."
    );
    say(context, &next)
}

/// Whether the settings have a table for GitHub. A second one would be a mistake.
fn has_table(settings: &Path) -> bool {
    let text = fs::read_to_string(settings).unwrap_or_default();
    let table = text.parse::<toml::Table>();
    table.is_ok_and(|table| table.contains_key("github"))
}

/// Shows as whom GitHub is used and which repos can't be read. Jira works without
/// it, so nothing here is a failure.
pub(super) fn set_up(context: &mut Context, reached: &Reached) -> Result<(), String> {
    if !reached.has_settings && is_missing(&context.paths.config_file) {
        return Ok(());
    }
    let config = load(context)?;
    let repos = repos_on_github(&config);
    let step = SetupStep::GitHub;
    if repos.is_empty() {
        end(context, step, StepEnd::LeftOut("needs a repo".into()));
        return Ok(());
    }
    begin(context, step);
    let runtime = runtime()?;
    let connected = match connect(context, &runtime, &config.github) {
        Err(SetupError::Skipped) => {
            end(context, step, StepEnd::skipped());
            return say_unchecked(context, "GitHub");
        }
        Err(error) => return Err(stopped(context, &error, reached)),
        Ok(Ok(connected)) => connected,
        Ok(Err(error)) => {
            let why = match error.in_profile(&context.flags) {
                PortError::NotConnected { next, .. } => next,
                other => other.to_string(),
            };
            end(context, step, StepEnd::Partly("not connected yet".into()));
            return say(context, &format!("GitHub is not connected yet. {why}"));
        }
    };
    let how = match connected.source {
        Source::Gh => "the login of gh",
        Source::Own => "your own token",
    };
    let name = &connected.me.name;
    say(
        context,
        &format!("GitHub is connected as {name}, with {how}."),
    )?;
    warn(context, &connected)?;
    let who = format!("connected as {name}");
    let reader = Reader::new(connected.client);
    let mut unread = 0;
    for repo in repos {
        let reading = try_to_read(&reader, &repo);
        let read = context.talk(|talk| wait_for(talk, &runtime, Wait::GitHubRepo, reading));
        unread += usize::from(!matches!(read, Ok(Ok(()))));
        match read {
            Ok(Ok(())) => {}
            Err(SetupError::Skipped) => say_unchecked(context, &repo)?,
            Ok(Err(error)) => say(context, &format!("{repo} can't be read: {error}"))?,
            Err(error) => return Err(stopped(context, &error, reached)),
        }
    }
    let reached = match unread {
        0 => StepEnd::Done(who),
        count => StepEnd::Partly(format!("{who}, but {} not read", count_of(count, "repo"))),
    };
    end(context, step, reached);
    Ok(())
}

fn say_unchecked(context: &mut Context, what: &str) -> Result<(), String> {
    let flags = &context.flags;
    let next = format!("To check it, run: cruisectl setup{flags}");
    say(context, &format!("{what} isn't checked yet. {next}"))
}

fn stopped(context: &Context, error: &SetupError, reached: &Reached) -> String {
    let saved = saved_so_far(context, reached.account.as_ref(), reached.token);
    let flags = &context.flags;
    format!("{error} {saved} GitHub isn't checked yet. To go on, run: cruisectl setup{flags}")
}

async fn try_to_read(reader: &Reader, repo: &str) -> Result<(), Failed> {
    let (owner, name) = repo.split_once('/').unwrap_or((repo, ""));
    let path = ["repos", owner, name];
    reader.get::<IgnoredAny>(&path, &[]).await.map(drop)
}

/// The same login as the engine's, with the same texts if it fails.
fn connect(
    context: &mut Context,
    runtime: &Runtime,
    github: &GitHubConfig,
) -> Result<Result<Connected, PortError>, SetupError> {
    let (store, env, way) = (context.store.clone(), context.env, context.github);
    let flags = context.flags.clone();
    let connecting = async {
        let stored = if github.token == TokenFrom::Gh {
            None
        } else {
            let reading = Reading::start(store, Service::Github);
            Some(reading.answer().await)
        };
        let ways = Ways::new(github, stored, env, &flags)?;
        let connected = way(ways.wanted).await;
        connected.map_err(|error| Ways::explained(ways.why_not_own, error))
    };
    context.talk(|talk| wait_for(talk, runtime, Wait::GitHubLogin, connecting))
}

fn warn(context: &mut Context, connected: &Connected) -> Result<(), String> {
    let warning = connected.abilities.warning();
    warning.map_or(Ok(()), |warning| say(context, warning))
}

fn log_in(
    context: &Context,
    runtime: &Runtime,
    github: &GitHubConfig,
    from: TokenFrom,
    own: Option<Secret>,
) -> Result<Connected, Failed> {
    let wanted = Wanted {
        host: github.host.clone(),
        user: github.user.clone(),
        from,
        own,
        hidden: Hidden::default(),
        old: None,
    };
    runtime.block_on((context.github)(wanted))
}
