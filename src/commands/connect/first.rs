//! What the first start asks before the UI opens.

use std::io;

use super::super::{Context, say};
use super::{Now, add_jira, issues, runtime, set_up_repos};
use crate::config::Config;
use crate::config::setup::{AboutQuestion, SetupError};
use crate::files::{self, is_missing};
use crate::paths::{Paths, create_private_dir};

/// This file beside the data says that the user doesn't want to be asked.
pub(super) const NOT_NOW: &str = "jira-not-now";

/// What came out of the offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::commands) enum Offered {
    /// Nothing has changed.
    Nothing,
    /// The settings may say more now.
    Asked,
    /// The user wants to see the demo.
    Demo,
}

/// What the user wants to do first.
enum FirstWish {
    Demo,
    Connect,
    /// The stories are issues of GitHub.
    ShowIssues,
    /// To go on without both, now and at every other start.
    Never,
}

/// Offers to add what the settings lack, before the UI opens. If the user wants none of it,
/// the Jira screens say how to do it. A missing token is none of it: only the engine
/// asks the keyring at a start.
pub(in crate::commands) fn offer(
    context: &mut Context,
    config: &Config,
) -> Result<Offered, String> {
    let has_board = config.jira.as_ref().map(|jira| jira.board.is_some());
    if config.issues.is_some() || has_board == Some(true) {
        return Ok(Offered::Nothing);
    }
    if context.paths.data_dir.join(NOT_NOW).exists() {
        return Ok(Offered::Nothing);
    }
    let now = Now {
        is_new: is_missing(&context.paths.config_file),
        account: config.jira.clone(),
        has_repos: !config.repos.is_empty(),
        has_issues: false,
    };
    // Whoever has repos only wants what is offered here.
    let steps = now.steps(!now.has_repos);
    context.talk(|talk| talk.plan(now.title(), &steps));
    let asked = if now.account.is_none() {
        ask_first_wish(context)
    } else {
        ask_for_board(context)
    };
    let wish = match asked {
        Ok(FirstWish::Demo) => return Ok(Offered::Demo),
        Ok(wish @ (FirstWish::Connect | FirstWish::ShowIssues)) => wish,
        Ok(FirstWish::Never) => {
            if let Err(error) = remember_no(context.paths) {
                let note = "Could not remember that, so the next start asks again";
                say(context, &format!("{note}: {}.", error.kind()))?;
            }
            return Ok(Offered::Nothing);
        }
        // Unlike a no, it isn't remembered.
        Err(SetupError::Skipped) => return Ok(Offered::Nothing),
        Err(SetupError::Io(error)) => {
            let kind = error.kind();
            return Err(format!("Could not read the answer: {kind}. Try again."));
        }
        Err(error) => return Err(error.to_string()),
    };
    let now = Now::read(context)?;
    if now.has_stories() {
        // Another window was faster.
        return Ok(Offered::Asked);
    }
    if matches!(wish, FirstWish::ShowIssues) {
        if now.account.is_none() {
            let reached = issues::set_up(context, &now, !now.has_repos)?;
            context.follows_first_setup = reached.has_work();
        }
        return Ok(Offered::Asked);
    }
    let reached = add_jira(context, &runtime()?, &now, None, !now.has_repos)?;
    // Lines of text don't ask how to log in, and the engine says the rest.
    if !now.has_repos && context.has_guide() {
        set_up_repos(context, &reached)?;
    }
    context.follows_first_setup = reached.has_work();
    Ok(Offered::Asked)
}

fn ask_first_wish(context: &mut Context) -> Result<FirstWish, SetupError> {
    let ways = [
        ("See a demo with made-up stories", FirstWish::Demo),
        ("Connect Jira", FirstWish::Connect),
        ("Show issues of GitHub", FirstWish::ShowIssues),
        ("Neither, and don't ask again", FirstWish::Never),
    ];
    let texts = ways.each_ref().map(|(text, _)| text.to_string());
    let meaning = format!(
        "The demo needs no account, and :connect leads on from there. You can also choose \
         at any time with: cruisectl setup{}",
        context.flags
    );
    let chosen = context.talk(|talk| {
        talk.say("Jira isn't connected yet.")?;
        talk.explain(AboutQuestion {
            question: Some("What do you want to do first?".into()),
            skip: Some("Not now"),
            ..AboutQuestion::meaning(meaning)
        });
        talk.choose("your first step", &texts)
    })?;
    let wish = ways.into_iter().nth(chosen).map(|(_, wish)| wish);
    wish.ok_or(SetupError::Cancelled)
}

fn ask_for_board(context: &mut Context) -> Result<FirstWish, SetupError> {
    let meaning = format!(
        "After a no, this isn't asked again. To do it later, run: cruisectl setup{}",
        context.flags
    );
    let is_yes = context.talk(|talk| {
        talk.explain(AboutQuestion {
            skip: Some("Not now"),
            ..AboutQuestion::meaning(meaning)
        });
        talk.agree("Your settings have no Jira board yet. Choose it now?")
    })?;
    Ok(if is_yes {
        FirstWish::Connect
    } else {
        FirstWish::Never
    })
}

fn remember_no(paths: &Paths) -> io::Result<()> {
    create_private_dir(&paths.data_dir)?;
    files::replace(&paths.data_dir.join(NOT_NOW), "")
}
