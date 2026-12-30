//! Starts Copilot for a step.

use async_trait::async_trait;
use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::company::COMPANY;
use super::home::{self, Opened, SEARCH, StepHome, TOKEN};
use super::live::{ODD_FOLDER, unusable};
use super::meter::Meter;
use super::step::Copilot;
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
use crate::agent::start::crashed;
use crate::agent::task::task;
use crate::agent::verdict::Verdict;
use crate::agent::{AgentPlace, Rights, Runner, StepJob};
use crate::ai::Program;
use crate::domain::Price;
use crate::domain::work::WorkId;
use crate::pty::{AgentHome, Piped};

const READS: [&str; 4] = ["view", "rg", "grep", "glob"];
const RUNS: [&str; 5] = ["bash", "read_bash", "write_bash", "stop_bash", "list_bash"];
/// Which of them there are depends on the model.
const CHANGES: [&str; 3] = ["apply_patch", "edit", "create"];

/// There must be no `-p`: with it, the task on the standard input is ignored.
const OPTIONS: [&str; 14] = [
    "--output-format=json",
    "--stream=off",
    "--no-ask-user",
    // Nothing in the work folder may give orders, such as an `AGENTS.md` that an agent has left
    // for the one that reviews its work.
    "--no-custom-instructions",
    "--no-auto-update",
    // Neither GitHub nor a log gets a copy.
    "--sync-session=off",
    "--log-level=none",
    "--disable-client-telemetry",
    "--disable-builtin-mcps",
    // The option before leaves this one on.
    "--disable-mcp-server=computer-use",
    "--no-color",
    // Nobody is there to ask. The list of tools and our sandbox say what it may do. None of
    // these makes it trust the folder, so the repo can start nothing.
    "--allow-all-tools",
    "--allow-all-paths",
    "--allow-all-urls",
];

/// All that an agent with these rights may use.
pub(super) fn tools(rights: Rights) -> impl Iterator<Item = &'static str> {
    let (runs, changes) = match rights {
        Rights::Read => (&[][..], &[][..]),
        Rights::Try => (&RUNS[..], &[][..]),
        Rights::Write => (&RUNS[..], &CHANGES[..]),
    };
    READS.iter().chain(runs).chain(changes).copied()
}

pub(super) struct CopilotAgent;

#[async_trait]
impl Agent for CopilotAgent {
    fn company(&self) -> &'static Company {
        &COMPANY
    }

    fn login_command(&self, folder: &str) -> String {
        TOKEN.login_command(folder)
    }

    fn renews_login(&self) -> bool {
        false
    }

    fn needs(&self, folders: &Folders, _: Option<&str>) -> Option<String> {
        let needs = "GitHub Copilot CLI needs a fine-grained token of GitHub that only has the \
                     permission \"Copilot Requests\". Another login doesn't work.";
        (!home::finds_token(folders)).then(|| needs.into())
    }

    /// Some plans don't count in credits.
    fn price(&self, _: Option<&str>) -> Price {
        Price::TellsSome
    }

    fn receiver(&self, _: Option<&str>) -> Option<&'static str> {
        Some("GitHub")
    }

    fn check_model(&self, _: Option<&str>) -> Result<(), LiveError> {
        Ok(())
    }

    /// In a terminal, it asks whether to trust the folder. After a yes, it starts programs that
    /// the repo names.
    fn check_terminal(&self) -> Result<(), LiveError> {
        Err(LiveError::OnlyByItself(Program::Copilot))
    }

    fn is_conversation_gone(&self, folders: &Folders, work: &WorkId, conversation: Uuid) -> bool {
        home::has_forgotten(folders, work, conversation)
    }

    async fn place(&self, runner: &Runner, place: &AgentPlace) -> Result<AgentPlace, Refusal> {
        runner.place_of_copilot(place).await
    }

    async fn open(
        &self,
        _: &Runner,
        _: &AgentPlace,
        _: &LiveJob,
    ) -> Result<(AgentHome, Box<dyn Care>), Refusal> {
        Err(no_terminal())
    }

    async fn asks_the_user(
        &self,
        _: &Runner,
        _: &AgentHome,
        _: &AgentPlace,
    ) -> Result<(), Refusal> {
        Err(no_terminal())
    }

    fn step(&self, job: &StepJob, _: &AgentPlace) -> Result<Box<dyn Step>, String> {
        Ok(Box::new(Copilot::new(job)))
    }
}

fn no_terminal() -> Refusal {
    unusable(&LiveError::OnlyByItself(Program::Copilot).to_string())
}

/// The token of a step, which stays as it is.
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
impl Step for Copilot {
    async fn start(
        self: Box<Self>,
        runner: &Runner,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        stop: &CancellationToken,
    ) -> Result<(Piped, Box<dyn Running>), Refusal> {
        let started = runner.start_copilot(work, place, job, stop).await;
        started.map(|(piped, kept)| (piped, running(*self, kept)))
    }
}

#[async_trait]
impl Counted<Kept> for Copilot {
    async fn count_with(
        &mut self,
        kept: &mut Kept,
        _: &Runner,
        _: &AgentPlace,
        _: &Followed,
        _: &CancellationToken,
    ) {
        if let Some(meter) = kept.meter.take() {
            let (before, owed) = (meter.nano_before(), meter.owed);
            let used = spawn_blocking(move || meter.end()).await;
            self.measure(before, used.unwrap_or(None), owed);
        }
        if self.is_stuck() {
            kept.step.forget();
        }
    }
}

impl Runner {
    async fn start_copilot(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        stop: &CancellationToken,
    ) -> Result<(Piped, Kept), Refusal> {
        let place = &self.place_of_copilot(place).await?;
        let opened = self.copilot_home(*work, job.conversation, job.rights, place, stop);
        let Opened { home, step } = opened.await?;
        let conversations = step.conversations();
        let starting = async {
            // Before the agent writes there. Without it, nothing would limit the price.
            let meter = spawn_blocking(move || Meter::new(conversations)).await;
            let meter = meter.map_err(crashed)?;
            let call = command(job, &home, &meter)?;
            let piped = self.start_in(home, place, job, call).await?;
            Ok((piped, Some(meter)))
        };
        match starting.await {
            Ok((piped, meter)) => Ok((piped, Kept { step, meter })),
            Err(refusal) => {
                // Whether there is another token by now doesn't matter here.
                let _ = spawn_blocking(move || step.close()).await;
                Err(refusal)
            }
        }
    }
}

pub(super) fn command(job: &StepJob, home: &AgentHome, meter: &Meter) -> Result<Call, Refusal> {
    let folder = home.folder.to_str().ok_or_else(|| unusable(ODD_FOLDER))?;
    let conversation = job.conversation;
    let option = if conversation.is_started {
        "--resume"
    } else {
        "--session-id"
    };
    let tools: Vec<_> = tools(job.rights).collect();
    let mut arguments: Vec<String> = OPTIONS.map(String::from).into();
    arguments.push(format!("--available-tools={}", tools.join(",")));
    arguments.push(format!("{option}={}", conversation.id));
    let credits = job.limits.dollars.map(|dollars| meter.credits(dollars));
    arguments.extend(credits.map(|credits| format!("--max-ai-credits={credits}")));
    // In one argument, so that no name can become an option.
    let model = job.choice.model.as_ref();
    arguments.extend(model.map(|model| format!("--model={model}")));
    let mut environment = vec![
        ("COPILOT_HOME", folder.into()),
        ("COPILOT_CACHE_HOME", format!("{folder}/cache").into()),
        // The option leaves the updates of plugins on.
        ("COPILOT_AUTO_UPDATE", "false".into()),
        ("COPILOT_PLUGIN_DIR_ONLY", "true".into()),
        // Otherwise the agent's commands get the variables of a login shell.
        ("COPILOT_DISABLE_LOGIN_SHELL_ENV", "1".into()),
    ];
    if job.rights != Rights::Write {
        environment.push(("RIPGREP_CONFIG_PATH", format!("{folder}/{SEARCH}").into()));
        // This search has other rules for what it leaves out.
        environment.push(("USE_TGREP", "false".into()));
    }
    Ok(Call {
        program: Program::Copilot.command(),
        arguments,
        environment,
        // It has no option for the form of an answer.
        input: task(job, job.shape.as_ref().map(ask_for).as_deref()),
        hosts: &HOSTS,
        model: None,
    })
}
