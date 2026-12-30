//! What has to be known about the installed Copilot before a step.

use std::sync::PoisonError;

use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::files::HIDDEN;
use super::home::{self, Opened};
use crate::agent::home::HomeError;
use crate::agent::refusal::Refusal;
use crate::agent::start::crashed;
use crate::agent::{AgentPlace, Rights, Runner};
use crate::ai::{self, AiError, Version};
use crate::domain::work::{Conversation, WorkId};
use crate::pty::StartError;

const PROGRAM: ai::Program = ai::Program::Copilot;
/// The oldest one that was seen keeping to the tools that we allow.
const FIRST: Version = Version(1, 0, 129);
const AFTER: Version = Version(2, 0, 0);

pub(super) const ODD_FOLDER: &str =
    "The folder for the data of cruisectl has a name that isn't text, so Copilot can't use it.";

impl Runner {
    /// Makes the home of a step, with the token. The version comes first, since others may not
    /// keep to our settings.
    pub(super) async fn copilot_home(
        &self,
        work: WorkId,
        conversation: Conversation,
        rights: Rights,
        place: &AgentPlace,
        stop: &CancellationToken,
    ) -> Result<Opened, Refusal> {
        let version = self.ask_program(PROGRAM, &["--version"], place, None, stop);
        let version = version.await.map_err(|refusal| match refusal {
            Refusal::Start(StartError::NoInterpreter { .. }) => unusable(HIDDEN),
            other => other,
        })?;
        let version = version.whole().map_err(|_| unusable(HIDDEN))?;
        check_version(&version).map_err(Refusal::Version)?;

        let data_dir = self.data_dir.clone();
        let opening = spawn_blocking(move || home::open(&data_dir, work, conversation, rights));
        let (opened, values) = opening.await.map_err(crashed)?.map_err(Refusal::Home)?;
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        seen.add(values);
        Ok(opened)
    }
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
        advice: "Agents need GitHub Copilot CLI 1.0.129 or newer, but not 2.0 yet.",
    })
}
