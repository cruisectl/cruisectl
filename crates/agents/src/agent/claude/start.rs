//! Claude Code as an agent, with a copy of the login that it can't renew.

use std::io::ErrorKind;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{COMPANY, Claude, command};
use crate::agent::agents::{Agent, Care, Counted, Running, Step, running};
use crate::agent::company::Company;
use crate::agent::follow::Followed;
use crate::agent::home::{Folders, finds_login};
use crate::agent::keeper::Keeper;
use crate::agent::live::{LiveError, LiveJob};
use crate::agent::refusal::Refusal;
use crate::agent::{AgentPlace, Runner, StepJob};
use crate::ai;
use crate::domain::Price;
use crate::domain::work::WorkId;
use crate::pty::{AgentHome, Piped, without_keychain};

const PROGRAM: ai::Program = ai::Program::Claude;

pub(super) struct ClaudeAgent;

#[async_trait]
impl Agent for ClaudeAgent {
    fn company(&self) -> &'static Company {
        &COMPANY
    }

    fn login_command(&self, folder: &str) -> String {
        let command = PROGRAM.login_command();
        // On macOS, Claude Code keeps its login in the keychain, which no agent can reach. Only if
        // that refuses, it takes a file in this folder, as on Linux.
        let command = if cfg!(target_os = "macos") {
            without_keychain(command)
        } else {
            command.into()
        };
        format!("cd '{folder}' && CLAUDE_CONFIG_DIR='{folder}' {command}")
    }

    fn needs(&self, folders: &Folders, _: Option<&str>) -> Option<String> {
        let needs = "Claude Code needs a login of its own for agents.";
        (!finds_login(folders)).then(|| needs.into())
    }

    fn price(&self, _: Option<&str>) -> Price {
        Price::Told
    }

    fn receiver(&self, _: Option<&str>) -> Option<&'static str> {
        Some("Anthropic")
    }

    fn check_model(&self, _: Option<&str>) -> Result<(), LiveError> {
        Ok(())
    }

    fn is_conversation_gone(&self, folders: &Folders, work: &WorkId, conversation: Uuid) -> bool {
        let own = folders.own(work, conversation);
        let name = format!("{conversation}.jsonl");
        // The program names a folder in there after the one that it works in.
        let Ok(mut folders) = own.join("projects").read_dir() else {
            return false;
        };
        folders.all(|folder| {
            let file = folder.map(|folder| folder.path().join(&name));
            let data = file.and_then(|file| file.symlink_metadata());
            let gone = [ErrorKind::NotFound, ErrorKind::NotADirectory];
            data.is_err_and(|error| gone.contains(&error.kind()))
        })
    }

    async fn open(
        &self,
        runner: &Runner,
        _: &AgentPlace,
        job: &LiveJob,
    ) -> Result<(AgentHome, Box<dyn Care>), Refusal> {
        let conversation = job.conversation.id;
        // It is the only conversation of this home, so its name says it all.
        let work = WorkId(conversation);
        let (home, copy) = runner
            .open_home(&work, PROGRAM, conversation, &CancellationToken::new())
            .await?;
        Ok((home, Box::new(runner.keeper(copy))))
    }

    /// Its options say so, and it has no settings of ours that could be left out.
    async fn asks_the_user(
        &self,
        _: &Runner,
        _: &AgentHome,
        _: &AgentPlace,
    ) -> Result<(), Refusal> {
        Ok(())
    }

    fn needs_version(&self, job: &LiveJob) -> bool {
        job.continues_after_limit
    }

    fn goes_on_in_terminal(&self) -> bool {
        true
    }

    fn step(&self, job: &StepJob, _: &AgentPlace) -> Result<Box<dyn Step>, String> {
        Ok(Box::new(Claude::new(job)))
    }
}

#[async_trait]
impl Step for Claude {
    async fn start(
        self: Box<Self>,
        runner: &Runner,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        stop: &CancellationToken,
    ) -> Result<(Piped, Box<dyn Running>), Refusal> {
        let opened = runner.open_home(work, PROGRAM, job.conversation.id, stop);
        let (home, copy) = opened.await?;
        let keeper = runner.keeper(copy);
        let call = command(job, &home.folder);
        match runner.start_in(home, place, job, call).await {
            Ok(piped) => Ok((piped, running(*self, keeper))),
            Err(refusal) => {
                Box::new(keeper).finish().await;
                Err(refusal)
            }
        }
    }
}

/// It tells all of it by itself.
#[async_trait]
impl Counted<Keeper> for Claude {
    async fn count_with(
        &mut self,
        _: &mut Keeper,
        _: &Runner,
        _: &AgentPlace,
        _: &Followed,
        _: &CancellationToken,
    ) {
    }
}
