//! Starts Antigravity CLI for a step.

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::company::COMPANY;
use super::home::{self, Opened, StepHome};
use super::key::KEY;
use super::live::unusable;
use super::meter::Meter;
use super::settings::{AGENT, Mode};
use super::step::Antigravity;
use super::terminal::HOSTS;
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
use crate::agent::words::start_of;
use crate::agent::{AgentPlace, Runner, StepJob};
use crate::ai;
use crate::domain::Price;
use crate::domain::work::WorkId;
use crate::pty::{AgentHome, Piped};

/// Antigravity CLI leaves out the middle of a longer task without a word, in bytes. Seen at
/// about 192,000.
const MOST_AT_ONCE: usize = 150_000;
/// It shows a file up to 46 KB whole, also one with a single line, and cuts longer ones.
const MOST_OF_PART: usize = 40_000;

const ODD_HOME: &str = "The folder for the data of cruisectl has a name that isn't text, so \
    Antigravity CLI can't use it.";

pub(super) struct AntigravityAgent;

#[async_trait]
impl Agent for AntigravityAgent {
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
        let needs = "Antigravity CLI needs a Gemini API key of Google. An account of Google \
                     doesn't work.";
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

    async fn open(
        &self,
        runner: &Runner,
        place: &AgentPlace,
        job: &LiveJob,
    ) -> Result<(AgentHome, Box<dyn Care>), Refusal> {
        let opened = runner.antigravity_in_terminal(place, job.conversation);
        let Opened { home, step, .. } = opened.await?;
        Ok((home, Box::new(Kept { step, meter: None })))
    }

    async fn asks_the_user(
        &self,
        runner: &Runner,
        home: &AgentHome,
        place: &AgentPlace,
    ) -> Result<(), Refusal> {
        runner.antigravity_asks(home, place).await
    }

    fn step(&self, job: &StepJob, place: &AgentPlace) -> Result<Box<dyn Step>, String> {
        Ok(Box::new(Antigravity::new(job, place)))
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
impl Step for Antigravity {
    async fn start(
        mut self: Box<Self>,
        runner: &Runner,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        stop: &CancellationToken,
    ) -> Result<(Piped, Box<dyn Running>), Refusal> {
        let started = runner.start_antigravity(work, place, job, &mut self, stop);
        let (piped, kept) = started.await?;
        Ok((piped, running(*self, kept)))
    }
}

#[async_trait]
impl Counted<Kept> for Antigravity {
    /// What it held back until its end is only in the file of the conversation.
    async fn count_with(
        &mut self,
        kept: &mut Kept,
        _: &Runner,
        _: &AgentPlace,
        _: &Followed,
        _: &CancellationToken,
    ) {
        if let Some(meter) = &mut kept.meter {
            meter.look().await;
            self.measure(meter);
        }
        if self.is_stuck() {
            kept.step.forget();
        }
    }
}

impl Runner {
    async fn start_antigravity(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        program: &mut Antigravity,
        stop: &CancellationToken,
    ) -> Result<(Piped, Kept), Refusal> {
        let kept = Some((*work, job.conversation));
        let mode = Mode::Step;
        let opened = self.antigravity_home(place, mode, kept, stop).await?;
        let Opened {
            mut home,
            step,
            goes_on,
        } = opened;
        let starting = async {
            let empty = home.starts_in.as_ref().and_then(|empty| empty.to_str());
            program.starts_in(empty.ok_or_else(|| unusable(ODD_HOME))?.into());
            let mut call = command(job, goes_on);
            if call.input.len() > MOST_AT_ONCE {
                let parts = parts(&call.input);
                let (folder, files) = step.save_task(&parts).map_err(|error| {
                    let kind = error.kind();
                    unusable(&format!("The task of the agent can't be saved: {kind}."))
                })?;
                home.reads.push(folder);
                let files = files.iter().map(|file| file.display().to_string());
                call.input = long_task(&files.collect::<Vec<_>>());
            }
            let meter = step.brain().map(|brain| program.meter(brain, goes_on));
            let piped = self.start_in(home, place, job, call).await?;
            Ok((piped, meter))
        };
        match starting.await {
            Ok((piped, meter)) => Ok((piped, Kept { step, meter })),
            Err(refusal) => {
                // Whether there is another key by now doesn't matter here.
                let _ = spawn_blocking(move || step.close()).await;
                Err(refusal)
            }
        }
    }
}

/// `goes_on` is the conversation to go on with, which Antigravity CLI has named itself.
pub(super) fn command(job: &StepJob, goes_on: Option<Uuid>) -> Call {
    // Without `--print`, it takes the task from the standard input, as nobody is there.
    let mut arguments = vec![
        format!("--agent={AGENT}"),
        "--output-format=stream-json".into(),
        // Otherwise a task that begins with a `/` would be a command.
        "--disable-slash-commands".into(),
    ];
    arguments.extend(goes_on.map(|id| format!("--conversation={id}")));
    // In one argument, so that no name can become an option.
    let model = job.choice.model.as_ref();
    arguments.extend(model.map(|model| format!("--model={model}")));
    Call {
        program: ai::Program::Antigravity.command(),
        arguments,
        // They come with the home.
        environment: Vec::new(),
        // It has an option for the form of an answer, but then an agent that never uses the
        // tool for it gives none at all.
        input: task(job, job.shape.as_ref().map(ask_for).as_deref()),
        hosts: &HOSTS,
        model: None,
    }
}

/// The task cut into parts that it can read whole.
pub(super) fn parts(mut task: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    while !task.is_empty() {
        let (part, rest) = task.split_at(start_of(task, MOST_OF_PART).len());
        parts.push(part);
        task = rest;
    }
    parts
}

fn long_task(files: &[String]) -> String {
    let list: String = files.iter().map(|file| format!("- `{file}`\n")).collect();
    format!(
        "Your task is too long for one message, so it is in {} files. Read all of them with \
         `read_file`, whole and in this order, before you do anything else. The text goes on from \
         one file to the next, also in the middle of a line. Then do what it says.\n\n{list}",
        files.len()
    )
}
