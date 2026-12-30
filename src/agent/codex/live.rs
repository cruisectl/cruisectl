//! Codex in a terminal, and whether it asks the user there, or nobody in a step.
//!
//! In a folder without trust it asks before each command and each change of a file. But a
//! company can switch that off without a word, and so could a later version. So it is asked
//! before each start what it makes of our settings.

use std::sync::PoisonError;

use serde_json::Value;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::files::HIDDEN;
use super::home::{self, StepHome, Use};
use super::settings::{ALWAYS, ENDLESS, OFF, Questions};
use crate::agent::home::HomeError;
use crate::agent::live::LiveJob;
use crate::agent::refusal::Refusal;
use crate::agent::start::crashed;
use crate::agent::{AgentPlace, Runner};
use crate::ai::{self, AiError, Version};
use crate::domain::split_level;
use crate::pty::{AgentHome, StartError};

const PROGRAM: ai::Program = ai::Program::Codex;
/// The oldest one that was seen asking.
const FIRST: Version = Version(0, 180, 0);
const AFTER: Version = Version(1, 0, 0);

const ASKS_NOTHING: &str = "Codex doesn't say that it would ask you before it changes files or \
    runs commands, so the agent didn't start. Update cruisectl, or choose another AI program.";
const REFUSES_ALL: &str = "Codex doesn't say that it would work without asking, and nobody could \
    answer it in this step. Update cruisectl, or choose another AI program.";
const CANT_GO_ON: &str = "Codex can't go on with an earlier conversation in a terminal yet. Start \
    a new agent for the story.";
const ODD_FOLDER: &str = "The work folder has a name that isn't text, so Codex can't use it.";

impl Runner {
    /// Makes the home for a conversation in a terminal, with the key.
    ///
    /// It has to be a new one, since nothing of an earlier one is kept.
    pub(super) async fn codex_in_terminal(
        &self,
        place: &AgentPlace,
        job: &LiveJob,
    ) -> Result<(AgentHome, StepHome), Refusal> {
        if job.conversation.is_started {
            return Err(unusable(CANT_GO_ON));
        }
        let level = job
            .choice
            .model
            .as_deref()
            .and_then(|model| split_level(model).1);
        let how = Use::Terminal {
            level: level.map(Into::into),
        };
        self.codex_home(place, how, &CancellationToken::new()).await
    }

    /// Checks the version first, since others may not keep to our settings.
    pub(super) async fn codex_home(
        &self,
        place: &AgentPlace,
        how: Use,
        stop: &CancellationToken,
    ) -> Result<(AgentHome, StepHome), Refusal> {
        let version = self.ask_program(PROGRAM, &["--version"], place, None, stop);
        let version = version.await.map_err(|refusal| match refusal {
            Refusal::Start(StartError::NoInterpreter { .. }) => unusable(HIDDEN),
            other => other,
        })?;
        // With only a part of npm's package, it ends without an answer.
        let version = version.whole().map_err(|_| unusable(HIDDEN))?;
        check_version(&version).map_err(Refusal::Version)?;

        let folder = place.folder.to_str().ok_or_else(|| unusable(ODD_FOLDER))?;
        let (data_dir, folder) = (self.data_dir.clone(), folder.to_string());
        let company = self.company_folder(PROGRAM);
        let opening = spawn_blocking(move || home::open(&data_dir, &folder, how, &company));
        let opened = opening.await.map_err(crashed)?.map_err(Refusal::Home);
        let (home, step, values) = opened?;
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.add(values);
        Ok((home, step))
    }

    /// Whether Codex would ask the user in this home.
    pub(super) async fn codex_asks(
        &self,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal> {
        let stop = CancellationToken::new();
        self.check_questions(home, place, Questions::User, &stop)
            .await
    }

    /// Asks Codex what it makes of the settings in its home. It has the key then, but no
    /// network, and can change nothing in the folder.
    pub(super) async fn check_questions(
        &self,
        home: &AgentHome,
        place: &AgentPlace,
        questions: Questions,
        stop: &CancellationToken,
    ) -> Result<(), Refusal> {
        let question = ["doctor", "--json"];
        let asked = self.ask_program(PROGRAM, &question, place, Some(home.clone()), stop);
        // It ends with an error, because it looks for the network too.
        let answer = asked.await?.text;
        let about: Value = serde_json::from_str(&answer).map_err(|_| Refusal::Silent)?;
        let why = match questions {
            Questions::User => ASKS_NOTHING,
            Questions::Never => REFUSES_ALL,
        };
        if keeps_to(&about["checks"], questions) {
            Ok(())
        } else {
            Err(unusable(why))
        }
    }
}

pub(super) fn unusable(why: &str) -> Refusal {
    Refusal::Home(HomeError::Unusable(why.into()))
}

/// Its own verdict is "ok" also if a company has changed how it asks, so only the values
/// count. One that is missing is no yes.
fn keeps_to(checks: &Value, questions: Questions) -> bool {
    let (wanted, off) = match questions {
        Questions::User => ("UnlessTrusted", None),
        Questions::Never => ("Never", Some(ENDLESS)),
    };
    let policy = &checks["sandbox.helpers"]["details"]["approval policy"];
    let settings = &checks["config.load"]["details"];
    let Some(parts) = settings["enabled feature flags"].as_str() else {
        return false;
    };
    let parts: Vec<_> = parts.split(", ").collect();
    policy == wanted
        && settings["mcp servers"] == "0"
        && parts.contains(&ALWAYS)
        && !OFF.iter().chain(&off).any(|part| parts.contains(part))
}

/// Refuses versions that nobody has looked at, since they may not keep to our settings.
fn check_version(text: &str) -> Result<(), AiError> {
    let version = Version::find(text);
    if version.is_some_and(|version| version >= FIRST && version < AFTER) {
        return Ok(());
    }
    Err(AiError::WrongVersion {
        program: PROGRAM,
        version: version.map(|version| version.to_string()),
        advice: "Agents need Codex 0.180.0 or newer, but not 1.0 yet.",
    })
}
