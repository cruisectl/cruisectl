//! Connects GitHub, with the login of gh or with a token of the user.

mod ask;

use std::fs;
use std::path::Path;

use serde::de::IgnoredAny;
use tokio::runtime::Runtime;

use super::super::background::{runtime, tell_of_login};
use super::super::{Context, is_missing, say};
use super::{Reached, begin, count_of, current, end, load, nothing_saved, saved_so_far, token};
use crate::cli::Service;
use crate::config::setup::{SetupError, SetupStep, StepEnd, Wait, wait_for};
use crate::config::{GitHubConfig, TokenFrom};
use crate::engine::github_account::{Ways, repos_on_github};
use crate::github::{Connected, Failed, Reader, Source, Wanted};
use crate::ports::PortError;
use crate::secrets::github::entry;
use crate::secrets::{Hidden, Reading, Secret};
use ask::{LoginEnd, LoginTries};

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
    let config = if reached.has_settings {
        load(context)?
    } else {
        current(context)?
    };
    let repos = repos_on_github(&config);
    if repos.is_empty() {
        end(context, SetupStep::GitHub, StepEnd::needs("a repo"));
        return Ok(());
    }
    begin(context, SetupStep::GitHub);
    let runtime = runtime()?;
    let mut tries = LoginTries::new(&config.github);
    let login = log_in_for_setup(context, &runtime, &mut tries);
    if tries.is_answered {
        // Whoever stopped may have answered too.
        tell_of_login(context, Service::Github)?;
    }
    let (connected, is_saved) = match login {
        Err(SetupError::Skipped) => {
            let unchecked = StepEnd::LeftOut("not checked".into());
            end(context, SetupStep::GitHub, unchecked);
            return say_unchecked(context, "GitHub");
        }
        Err(error) => return Err(stopped(context, &error, reached)),
        Ok(LoginEnd::Connected {
            connected,
            is_saved,
        }) => (connected, is_saved),
        Ok(LoginEnd::LeftOut(why)) => {
            end(context, SetupStep::GitHub, why);
            // Without a login in the settings, the engine goes on as before.
            if !context.has_guide() || tries.github.token == TokenFrom::Any {
                return Ok(());
            }
            let next = format!("run: cruisectl setup{}", context.flags);
            let text = format!("GitHub isn't connected. To connect it, {next}");
            return say(context, &text);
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
    let who = format!("connected as {name}");
    warn(context, &connected)?;
    let reader = Reader::new(connected.client);
    let mut unread = 0;
    for repo in repos {
        let reading = try_to_read(&reader, &repo);
        let read = context.talk(|talk| wait_for(talk, &runtime, Wait::GitHubRepo, reading));
        match read {
            Ok(Ok(())) => {}
            Err(SetupError::Skipped) => say_unchecked(context, &repo)?,
            Ok(Err(error)) => {
                unread += 1;
                say(context, &format!("{repo} can't be read: {error}"))?;
            }
            Err(error) => return Err(stopped(context, &error, reached)),
        }
    }
    let reached = if !is_saved {
        StepEnd::Partly(format!("{who}, but the token isn't saved"))
    } else if unread > 0 {
        let repos = count_of(unread, "repo");
        StepEnd::Partly(format!("{who}, but {repos} can't be read"))
    } else {
        StepEnd::Done(who)
    };
    end(context, SetupStep::GitHub, reached);
    Ok(())
}

/// Asks how to log in where there is room for it. Lines of text take what the settings say,
/// as the engine does.
fn log_in_for_setup(
    context: &mut Context,
    runtime: &Runtime,
    tries: &mut LoginTries,
) -> Result<LoginEnd, SetupError> {
    if context.has_guide() {
        return tries.connect(context, runtime);
    }
    Ok(match connect(context, runtime, &tries.github)? {
        Ok(connected) => LoginEnd::Connected {
            connected,
            is_saved: true,
        },
        Err(error) => {
            let why = not_connected(error, &context.flags);
            context.talk(|talk| talk.say(&why))?;
            LoginEnd::LeftOut(StepEnd::LeftOut("not connected".into()))
        }
    })
}

fn not_connected(error: PortError, flags: &str) -> String {
    let why = match error.in_profile(flags) {
        PortError::NotConnected { next, .. } => next,
        other => other.to_string(),
    };
    format!("GitHub is not connected yet. {why}")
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
    runtime.block_on((context.github)(wanted(github, from, own)))
}

fn wanted(github: &GitHubConfig, from: TokenFrom, own: Option<Secret>) -> Wanted {
    Wanted {
        host: github.host.clone(),
        user: github.user.clone(),
        from,
        own,
        hidden: Hidden::default(),
        old: None,
    }
}
