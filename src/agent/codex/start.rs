//! Starts Codex for a step, after it has said what it makes of our settings.

use std::mem;

use tokio::task::spawn_blocking;
use tokio_util::sync::CancellationToken;

use super::Codex;
use super::home::{StepHome, Use};
use super::meter::Meter;
use super::settings::Questions;
use super::thread::Thread;
use crate::agent::answer::ask_for;
use crate::agent::program::Call;
use crate::agent::refusal::Refusal;
use crate::agent::start::add_variables;
use crate::agent::task::task;
use crate::agent::{AgentPlace, Runner, StepJob};
use crate::ai;
use crate::domain::work::WorkId;
use crate::pty::{AgentHome, Piped};

/// All that it can reach.
pub(in crate::agent) const HOSTS: [&str; 1] = ["api.openai.com"];

impl Runner {
    pub(in crate::agent) async fn start_codex(
        &self,
        work: &WorkId,
        place: &AgentPlace,
        job: &StepJob,
        program: &Codex,
        stop: &CancellationToken,
    ) -> Result<(Piped, StepHome, Option<Meter>), Refusal> {
        let place = &self.place_for(ai::Program::Codex, place).await?;
        let how = Use::Step(*work, job.conversation);
        let (home, step) = self.codex_home(place, how, stop).await?;
        let meter = step.meter(job.limits.turns);
        let starting = self.start_codex_in(home, &step, place, job, program, stop);
        match starting.await {
            Ok(piped) => Ok((piped, step, meter)),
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
