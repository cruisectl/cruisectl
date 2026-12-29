//! Starts Codex for a step, after it has said what it makes of our settings.

use std::mem;

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::Codex;
use super::company::COMPANY;
use super::home::{self, StepHome, Use};
use super::meter::Meter;
use super::settings::Questions;
use super::thread::Thread;
use crate::agent::agents::{Agent, Care, Counted, Running, Step, finished, running};
use crate::agent::answer::ask_for;
use crate::agent::company::Company;
use crate::agent::follow::Followed;
use crate::agent::home::Folders;
use crate::agent::keeper::Finished;
use crate::agent::live::{LiveError, LiveJob};
use crate::agent::program::Call;
use crate::agent::refusal::Refusal;
use crate::agent::start::add_variables;
use crate::agent::task::task;
use crate::agent::verdict::Verdict;
use crate::agent::{AgentPlace, Runner, StepJob};
use crate::ai;
use crate::domain::Price;
use crate::domain::work::WorkId;
use crate::pty::{AgentHome, Piped};

/// All that it can reach.
pub(super) const HOSTS: [&str; 1] = ["api.openai.com"];

pub(super) struct CodexAgent;

#[async_trait]
impl Agent for CodexAgent {
    fn company(&self) -> &'static Company {
        &COMPANY
    }

    fn login_command(&self, folder: &str) -> String {
        home::login_command(folder)
    }

    fn renews_login(&self) -> bool {
        false
    }

    fn needs(&self, folders: &Folders, _: Option<&str>) -> Option<String> {
        let needs = "Codex needs an API key of OpenAI. An account of ChatGPT doesn't work yet.";
        (!home::finds_key(folders)).then(|| needs.into())
    }

    /// It only counts tokens.
    fn price(&self, _: Option<&str>) -> Price {
        Price::Untold
    }

    fn receiver(&self, _: Option<&str>) -> Option<&'static str> {
        Some("OpenAI")
    }

    fn check_model(&self, _: Option<&str>) -> Result<(), LiveError> {
        Ok(())
    }

    fn is_conversation_gone(&self, folders: &Folders, work: &WorkId, conversation: Uuid) -> bool {
        home::has_forgotten(folders, work, conversation)
    }

    async fn place(&self, runner: &Runner, place: &AgentPlace) -> Result<AgentPlace, Refusal> {
        runner.place_of_codex(place).await
    }

    async fn open(
        &self,
        runner: &Runner,
        place: &AgentPlace,
        job: &LiveJob,
    ) -> Result<(AgentHome, Box<dyn Care>), Refusal> {
        let opened = runner.codex_in_terminal(place, job.conversation);
        let (home, step) = opened.await?;
        Ok((home, Box::new(Kept { step, meter: None })))
    }

    async fn asks_the_user(
        &self,
        runner: &Runner,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal> {
        runner.codex_asks(home, place).await
    }

    fn step(&self, job: &StepJob, place: &AgentPlace) -> Result<Box<dyn Step>, String> {
        Ok(Box::new(Codex::new(job, place)))
    }
}

/// The key of an agent, which stays as it is. Only a step counts how often it asks the model.
struct Kept {
    step: StepHome,
    meter: Option<Meter>,
}

#[async_trait]
impl Care for Kept {
    async fn watch(&mut self, over: &CancellationToken) {
        match &mut self.meter {
            Some(meter) => meter.watch(over).await,
            None => over.cancelled().await,
        }
    }

    fn is_over(&self) -> bool {
        self.meter.as_ref().is_some_and(Meter::is_over)
    }

    async fn verdict(&mut self) -> Verdict {
        Verdict::Ours
    }

    async fn finish(self: Box<Self>) -> Finished {
        let closing = spawn_blocking(move || self.step.close());
        finished(closing.await.unwrap_or(false))
    }
}

#[async_trait]
impl Step for Codex {
    async fn start(
        self: Box<Self>,
        runner: &Runner,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        stop: &CancellationToken,
    ) -> Result<(Piped, Box<dyn Running>), Refusal> {
        let started = runner.start_codex(work, place, job, &self, stop).await;
        started.map(|(piped, kept)| {
            let mut program = *self;
            program.count_from(kept.step.tokens_before());
            if let Some(meter) = &kept.meter {
                program.follow(meter);
            }
            (piped, running(program, kept))
        })
    }
}

#[async_trait]
impl Counted<Kept> for Codex {
    async fn count_with(
        &mut self,
        kept: &mut Kept,
        _: &Runner,
        _: &AgentPlace,
        followed: &Followed,
        _: &CancellationToken,
    ) {
        let Kept { step, meter } = kept;
        let Some(meter) = meter else {
            return;
        };
        meter.look().await;
        self.measure(meter);
        if self.is_stuck(followed.code.filter(|_| followed.cut.is_none())) {
            step.remember(None);
        } else if let Some(thread) = self.thread() {
            step.remember(Some(thread));
        }
    }
}

impl Runner {
    async fn start_codex(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        program: &Codex,
        stop: &CancellationToken,
    ) -> Result<(Piped, Kept), Refusal> {
        let place = &self.place_of_codex(place).await?;
        let how = Use::Step(*work, job.conversation);
        let (home, step) = self.codex_home(place, how, stop).await?;
        let meter = step.meter(job.limits.turns);
        let starting = self.start_codex_in(home, &step, place, job, program, stop);
        match starting.await {
            Ok(piped) => Ok((piped, Kept { step, meter })),
            Err(refusal) => {
                // Whether there is another key by now doesn't matter here.
                let _ = spawn_blocking(move || step.close()).await;
                Err(refusal)
            }
        }
    }

    async fn start_codex_in(
        &self,
        mut home: AgentHome,
        step: &StepHome,
        place: &AgentPlace,
        job: &StepJob,
        program: &Codex,
        stop: &CancellationToken,
    ) -> Result<Piped, Refusal> {
        let mut call = command(program, step.thread(), job, &home);
        // The check needs them too, or it would look at another home.
        add_variables(&mut home, mem::take(&mut call.environment))?;
        self.check_questions(&home, place, Questions::Never, stop)
            .await?;
        self.start_in(home, place, job, call).await
    }
}

/// `thread` is the conversation to go on with.
pub(super) fn command(
    program: &Codex,
    thread: Option<Thread>,
    job: &StepJob,
    home: &AgentHome,
) -> Call {
    let mut arguments: Vec<String> = vec![
        "exec".into(),
        // A setting that this version doesn't know is an error, and not left out.
        "--strict-config".into(),
        "--json".into(),
    ];
    // In one argument, so that no name can become an option.
    let model = program.model.as_ref();
    arguments.extend(model.map(|model| format!("--model={model}")));
    if let Some(thread) = thread {
        arguments.extend(["resume".into(), thread.id.to_string()]);
    }
    // The task comes from the standard input.
    arguments.push("-".into());
    Call {
        program: ai::Program::Codex.command(),
        arguments,
        environment: vec![
            ("CODEX_HOME", home.folder.clone().into()),
            // Otherwise its own notes would be in the reason of a failure.
            ("RUST_LOG", "off".into()),
        ],
        // It has an option for the form of an answer, but its service only takes some of
        // them.
        input: task(job, job.shape.as_ref().map(ask_for).as_deref()),
        hosts: &HOSTS,
        model: None,
    }
}
