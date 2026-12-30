//! Starts Gemini CLI for a step, after it has said which rules count.

use std::io;

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::NAME;
use super::company::COMPANY;
use super::files::check_folder;
use super::home::{self, StepHome};
use super::key::KEY;
use super::live::{ODD_FOLDER, unusable};
use super::meter::Meter;
use super::settings::Mode;
use super::step::Gemini;
use super::terminal::{HOSTS, environment, option_for_rules};
use crate::agent::agents::{Agent, Care, Counted, Running, Step, finished, running};
use crate::agent::answer::ask_for;
use crate::agent::company::Company;
use crate::agent::follow::Followed;
use crate::agent::home::Folders;
use crate::agent::keeper::Finished;
use crate::agent::live::{LiveError, LiveJob};
use crate::agent::program::Call;
use crate::agent::refusal::Refusal;
use crate::agent::task::task;
use crate::agent::verdict::Verdict;
use crate::agent::{AgentPlace, Runner, StepJob};
use crate::ai;
use crate::domain::Price;
use crate::domain::work::WorkId;
use crate::pty::{AgentHome, Piped};

pub(super) struct GeminiAgent;

#[async_trait]
impl Agent for GeminiAgent {
    fn company(&self) -> &'static Company {
        &COMPANY
    }

    fn login_command(&self, folder: &str) -> String {
        KEY.login_command(folder)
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

    fn receiver(&self, _: Option<&str>) -> Option<&'static str> {
        Some("Google")
    }

    fn check_model(&self, _: Option<&str>) -> Result<(), LiveError> {
        Ok(())
    }

    fn is_conversation_gone(&self, folders: &Folders, work: &WorkId, conversation: Uuid) -> bool {
        home::has_forgotten(folders, work, conversation)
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
        let meter = None;
        Ok((home, Box::new(Kept { step, meter })))
    }

    async fn asks_the_user(
        &self,
        runner: &Runner,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal> {
        runner.gemini_asks(home, place).await
    }

    fn step(&self, job: &StepJob, _: &AgentPlace) -> Result<Box<dyn Step>, String> {
        Ok(Box::new(Gemini::new(job)))
    }
}

/// The key of an agent, which stays as it is. Only a step has a file to count in.
struct Kept {
    step: StepHome,
    meter: Option<Meter>,
}

#[async_trait]
impl Care for Kept {
    async fn watch(&mut self, over: &CancellationToken) {
        over.cancelled().await;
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
impl Step for Gemini {
    async fn start(
        self: Box<Self>,
        runner: &Runner,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        stop: &CancellationToken,
    ) -> Result<(Piped, Box<dyn Running>), Refusal> {
        let started = runner.start_gemini(work, place, job, stop).await;
        started.map(|(piped, kept)| (piped, running(*self, kept)))
    }
}

#[async_trait]
impl Counted<Kept> for Gemini {
    async fn count_with(
        &mut self,
        kept: &mut Kept,
        _: &Runner,
        _: &AgentPlace,
        followed: &Followed,
        _: &CancellationToken,
    ) {
        let Kept { step, meter } = kept;
        if let Some((meter, (own, file))) = meter.take().zip(step.conversation()) {
            let owed = meter.owed;
            let used = on_disk(move || meter.end(&own, file.as_deref()))
                .await
                .flatten();
            self.measure(used, owed);
        }
        if self.is_stuck(followed.code.filter(|_| followed.cut.is_none())) {
            step.forget();
        }
    }
}

impl Runner {
    async fn start_gemini(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        stop: &CancellationToken,
    ) -> Result<(Piped, Kept), Refusal> {
        let place = &self.place_of_gemini(place).await?;
        check_folder(place).await?;
        let mode = Mode::Step(job.rights, job.limits.turns);
        let kept = Some((*work, job.conversation));
        let (home, step) = self.gemini_home(place, mode, kept, stop).await?;
        // Before the agent writes there.
        let meter = match step.conversation() {
            Some((own, file)) => {
                let others = step.other_conversations();
                on_disk(move || Meter::new(&own, file.as_deref(), others)).await
            }
            None => None,
        };
        let checked = self.check_rules_of_gemini(&home, place, mode, stop).await;
        let started = match (checked, command(job, &home)) {
            (Ok(()), Ok(call)) => self.start_in(home, place, job, call).await,
            (Err(refusal), _) | (_, Err(refusal)) => Err(refusal),
        };
        match started {
            Ok(piped) => Ok((piped, Kept { step, meter })),
            Err(refusal) => {
                // Whether there is another key by now doesn't matter here.
                let _ = spawn_blocking(move || step.close()).await;
                Err(refusal)
            }
        }
    }
}

/// Without what a step has used up, it is still a good one.
async fn on_disk<T: Send + 'static>(
    read: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Option<T> {
    let read = spawn_blocking(read).await.ok()?;
    let warn = |error: &io::Error| {
        tracing::warn!("could not read a conversation of {NAME}: {}", error.kind());
    };
    read.inspect_err(warn).ok()
}

pub(super) fn command(job: &StepJob, home: &AgentHome) -> Result<Call, Refusal> {
    let folder = home.folder.to_str().ok_or_else(|| unusable(ODD_FOLDER))?;
    let conversation = job.conversation;
    let option = if conversation.is_started {
        "--resume"
    } else {
        "--session-id"
    };
    let mut arguments = vec![
        // Without it, Gemini CLI ends in a folder that nobody has trusted.
        "--skip-trust".into(),
        option_for_rules(folder),
        "--output-format=stream-json".into(),
        format!("{option}={}", conversation.id),
    ];
    // In one argument, so that no name can become an option.
    let model = job.choice.model.as_ref();
    arguments.extend(model.map(|model| format!("--model={model}")));
    Ok(Call {
        program: ai::Program::Gemini.command(),
        arguments,
        environment: environment(folder, Mode::Step(job.rights, job.limits.turns)),
        // It has no option for the form of an answer.
        input: without_files(&task(job, job.shape.as_ref().map(ask_for).as_deref())),
        hosts: &HOSTS,
        model: None,
    })
}

/// Gemini CLI takes what follows an `@` for a file, looks for one with such a name, and adds it
/// to the task as if it were ours. In the data there is no `@` any more, so it stays whole.
fn without_files(task: &str) -> String {
    task.replace('@', "\\@")
}
