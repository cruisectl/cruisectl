//! What Gemini CLI says about itself before an agent starts, and whether it asks the user in a
//! terminal.
//!
//! A company or a later version could switch that off without a word. So it is asked before
//! each start whether it trusts the folder, and which rules count.

use std::sync::PoisonError;

use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::files::HIDDEN;
use super::home::{self, StepHome};
use super::settings::{Mode, has_only_our_rules};
use super::terminal::{environment, option_for_rules};
use crate::agent::home::HomeError;
use crate::agent::question::Answer;
use crate::agent::refusal::Refusal;
use crate::agent::start::{add_variables, crashed};
use crate::agent::{AgentPlace, Runner};
use crate::ai::{self, AiError, Version};
use crate::domain::work::{Conversation, WorkId};
use crate::pty::{AgentHome, StartError};

const PROGRAM: ai::Program = ai::Program::Gemini;
/// The oldest one that was seen asking.
const FIRST: Version = Version(0, 74, 1);
const AFTER: Version = Version(1, 0, 0);
/// It ends with this if nobody could be asked whether to trust the folder.
const NO_TRUST: i32 = 55;
const RULES_QUESTION: &str = "--prompt=/policies list";
/// It ends with this if it can't read its settings. It reads those of the repo also before it
/// tells its version.
const BAD_SETTINGS: i32 = 52;

const ASKS_NOTHING: &str = "Gemini CLI doesn't say that it would ask you before it changes files \
    or runs commands, so the agent didn't start. Update cruisectl, or choose another AI program.";
const OTHER_RULES: &str = "Gemini CLI doesn't say that it keeps to the tools that cruisectl \
    allows, so the agent didn't start. Update cruisectl, or choose another AI program.";
const CANT_GO_ON: &str = "Gemini CLI can't go on with an earlier conversation in a terminal yet. \
    Start a new agent for the story.";
const REPAIR: &str = "Gemini CLI can't read `.gemini/settings.json` in the work folder, so the \
    agent didn't start. Repair that file, or choose another AI program.";
pub(super) const ODD_FOLDER: &str =
    "The work folder has a name that isn't text, so Gemini CLI can't use it.";

impl Runner {
    /// Makes the home for a conversation in a terminal, with the key.
    ///
    /// It has to be a new one, since nothing of an earlier one is kept.
    pub(super) async fn gemini_in_terminal(
        &self,
        place: &AgentPlace,
        conversation: Conversation,
    ) -> Result<(AgentHome, StepHome), Refusal> {
        if conversation.is_started {
            return Err(unusable(CANT_GO_ON));
        }
        let stop = CancellationToken::new();
        self.gemini_home(place, Mode::Terminal, None, &stop).await
    }

    /// Makes the home of an agent, with the key. The version comes first, since others may not
    /// keep to our settings. Only a step has a conversation that is kept.
    pub(super) async fn gemini_home(
        &self,
        place: &AgentPlace,
        mode: Mode,
        kept: Option<(WorkId, Conversation)>,
        stop: &CancellationToken,
    ) -> Result<(AgentHome, StepHome), Refusal> {
        let version = self.ask_program(PROGRAM, &["--version"], place, None, stop);
        let version = version.await.map_err(|refusal| match refusal {
            Refusal::Start(StartError::NoInterpreter { .. }) => unusable(HIDDEN),
            other => other,
        })?;
        if version.code == Some(BAD_SETTINGS) {
            return Err(unusable(REPAIR));
        }
        let version = version.whole().map_err(|_| unusable(HIDDEN))?;
        check_version(&version).map_err(Refusal::Version)?;

        let folder = place.folder.to_str().ok_or_else(|| unusable(ODD_FOLDER))?;
        let (data_dir, folder) = (self.data_dir.clone(), folder.to_string());
        let opening = spawn_blocking(move || home::open(&data_dir, &folder, mode, kept));
        let opened = opening.await.map_err(crashed)?.map_err(Refusal::Home);
        let (home, step, values) = opened?;
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.add(values);
        Ok((home, step))
    }

    /// Whether Gemini CLI would ask the user in this home. It has the key for that, but no
    /// network, and can change nothing in the folder.
    pub(super) async fn gemini_asks(
        &self,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal> {
        let stop = CancellationToken::new();
        let (home, rules) = home_for_question(home, Mode::Terminal).await?;
        let question = [&*rules, RULES_QUESTION];
        let answer = self.ask_gemini(&home, place, &question, &stop).await?;
        if answer.code != Some(NO_TRUST) {
            return Err(unusable(ASKS_NOTHING));
        }
        let mode = Mode::Terminal;
        let has_ours = self.gemini_has_our_rules(&home, &rules, place, mode, &stop);
        if has_ours.await? {
            Ok(())
        } else {
            Err(unusable(ASKS_NOTHING))
        }
    }

    /// Whether a step in this home would only have the tools that we allow.
    pub(super) async fn check_rules_of_gemini(
        &self,
        home: &AgentHome,
        place: &AgentPlace,
        mode: Mode,
        stop: &CancellationToken,
    ) -> Result<(), Refusal> {
        let (home, rules) = home_for_question(home, mode).await?;
        let has_ours = self.gemini_has_our_rules(&home, &rules, place, mode, stop);
        if has_ours.await? {
            Ok(())
        } else {
            Err(unusable(OTHER_RULES))
        }
    }

    /// It only tells its rules in a folder with trust, or in a terminal.
    async fn gemini_has_our_rules(
        &self,
        home: &AgentHome,
        rules: &str,
        place: &AgentPlace,
        mode: Mode,
        stop: &CancellationToken,
    ) -> Result<bool, Refusal> {
        let question = ["--skip-trust", rules, RULES_QUESTION];
        let answer = self.ask_gemini(home, place, &question, stop).await?;
        Ok(has_only_our_rules(&answer.text, mode))
    }

    async fn ask_gemini(
        &self,
        home: &AgentHome,
        place: &AgentPlace,
        question: &[&str],
        stop: &CancellationToken,
    ) -> Result<Answer, Refusal> {
        self.ask_program(PROGRAM, question, place, Some(home.clone()), stop)
            .await
    }
}

/// Another home of the same agent, and the option for its rules.
async fn home_for_question(home: &AgentHome, mode: Mode) -> Result<(AgentHome, String), Refusal> {
    let home = home.clone();
    let preparing = spawn_blocking(move || home::for_question(&home));
    let home = preparing.await.map_err(crashed)?;
    let mut home = home.map_err(|error| Refusal::Home(error.into()))?;
    let folder = home.folder.to_str().ok_or_else(|| unusable(ODD_FOLDER))?;
    let (rules, variables) = (option_for_rules(folder), environment(folder, mode));
    add_variables(&mut home, variables)?;
    Ok((home, rules))
}

pub(super) fn unusable(why: &str) -> Refusal {
    Refusal::Home(HomeError::Unusable(why.into()))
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
        advice: "Agents need Gemini CLI 0.74.1 or newer, but not 1.0 yet.",
    })
}
