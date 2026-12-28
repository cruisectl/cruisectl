//! What Gemini CLI does as an agent, so far only in a terminal.

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::company::COMPANY;
use super::home::{self, StepHome};
use super::key;
use crate::agent::agents::{Agent, Care, Step, finished};
use crate::agent::company::Company;
use crate::agent::home::Folders;
use crate::agent::keeper::Finished;
use crate::agent::live::{LiveError, LiveJob};
use crate::agent::refusal::Refusal;
use crate::agent::verdict::Verdict;
use crate::agent::{AgentPlace, Runner, StepJob};
use crate::domain::Price;
use crate::domain::work::WorkId;
use crate::pty::AgentHome;

pub(super) struct GeminiAgent;

#[async_trait]
impl Agent for GeminiAgent {
    fn company(&self) -> &'static Company {
        &COMPANY
    }

    fn login_command(&self, folder: &str) -> String {
        key::login_command(folder)
    }

    fn renews_login(&self) -> bool {
        false
    }

    fn needs(&self, folders: &Folders, _: Option<&str>) -> Option<String> {
        let needs = "Gemini CLI needs an API key of Google. An account of Google doesn't work.";
        (!home::finds_key(folders)).then(|| needs.into())
    }

    /// It only counts tokens.
    fn price(&self, _: Option<&str>) -> Price {
        Price::Untold
    }

    fn check_model(&self, _: Option<&str>) -> Result<(), LiveError> {
        Ok(())
    }

    /// Nothing of it is kept.
    fn is_conversation_gone(&self, _: &Folders, _: &WorkId, _: Uuid) -> bool {
        true
    }

    async fn place(&self, runner: &Runner, place: &AgentPlace) -> Result<AgentPlace, Refusal> {
        runner.place_of_gemini(place).await
    }

    async fn open(
        &self,
        runner: &Runner,
        place: &AgentPlace,
        job: &LiveJob,
    ) -> Result<(AgentHome, Box<dyn Care>), Refusal> {
        let opened = runner.gemini_in_terminal(place, job.conversation);
        let (home, step) = opened.await?;
        Ok((home, Box::new(Kept(step))))
    }

    async fn asks_the_user(
        &self,
        runner: &Runner,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal> {
        runner.gemini_asks(home, place).await
    }

    fn works_by_itself(&self) -> bool {
        false
    }

    fn step(&self, _: &StepJob, _: &AgentPlace) -> Result<Box<dyn Step>, String> {
        Err("Gemini CLI can't work on a story by itself yet".into())
    }
}

/// The key of an agent, which stays as it is.
struct Kept(StepHome);

#[async_trait]
impl Care for Kept {
    async fn watch(&mut self, over: &CancellationToken) {
        over.cancelled().await;
    }

    async fn verdict(&mut self) -> Verdict {
        Verdict::Ours
    }

    async fn finish(self: Box<Self>) -> Finished {
        let closing = spawn_blocking(move || self.0.close());
        finished(closing.await.unwrap_or(false))
    }
}
