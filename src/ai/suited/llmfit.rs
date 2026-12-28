//! Asks llmfit. It gets no network, so that it can't send anything about this computer.

use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use serde::Deserialize;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::time::timeout;

use super::{
    AgentModel, CONTEXT, KNOWN, ModelPlace, Needs, SeenCard, SeenComputer, SuitedModels, Way,
    judge, sort,
};
use crate::ai::Environment;
use crate::clean::{clean, cut_to};
use crate::pty::find_bwrap;

const COMMAND: &str = "llmfit";
/// For all questions together. Each one takes less than a second.
const PATIENCE: Duration = Duration::from_secs(60);
/// How many questions run at the same time.
const AT_ONCE: usize = 4;
/// In bytes. An answer has a few thousand.
const MOST_OUTPUT: u64 = 256 * 1024;
/// In characters, of the reason why it failed.
const LONGEST_REASON: usize = 160;
/// In characters, of the name of a graphics card.
const LONGEST_NAME: usize = 60;
/// It sees the whole computer, or it couldn't say what there is, but it can't change or
/// send anything. Whatever it starts ends with it.
const SANDBOX: [&str; 13] = [
    "--unshare-net",
    "--unshare-pid",
    "--die-with-parent",
    "--new-session",
    "--ro-bind",
    "/",
    "/",
    "--dev-bind",
    "/dev",
    "/dev",
    "--proc",
    "/proc",
    "--",
];

/// The texts are for the user.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum LlmfitError {
    #[error("llmfit isn't installed.")]
    NotInstalled,
    #[error(
        "llmfit may only run without a network, and that needs bubblewrap. Install the package \
         bubblewrap."
    )]
    NoSandbox,
    #[error("llmfit may only run without a network, and that doesn't work here: {0}")]
    Sandbox(String),
    #[error("llmfit took too long, so cruisectl stopped it. Try again.")]
    TooSlow,
    #[error("llmfit failed: {0}")]
    Failed(String),
    #[error("cruisectl doesn't understand what llmfit says. Update both and try again.")]
    Unclear,
}

/// Asks llmfit which of our models suit this computer.
pub async fn suited_models(environment: &Environment) -> Result<SuitedModels, LlmfitError> {
    suited_within(PATIENCE, environment).await
}

pub(super) async fn suited_within(
    patience: Duration,
    environment: &Environment,
) -> Result<SuitedModels, LlmfitError> {
    let program = environment.find(COMMAND);
    let llmfit = Llmfit {
        environment,
        program: program.ok_or(LlmfitError::NotInstalled)?,
        bwrap: find_bwrap().ok_or(LlmfitError::NoSandbox)?,
    };
    let list = timeout(patience, llmfit.list()).await;
    list.map_err(|_| LlmfitError::TooSlow)?
}

struct Llmfit<'a> {
    environment: &'a Environment,
    program: PathBuf,
    bwrap: PathBuf,
}

impl Llmfit<'_> {
    async fn list(&self) -> Result<SuitedModels, LlmfitError> {
        let text = match self.ask(&["system"]).await? {
            Said::Answer(text) => text,
            Said::Refusal(why) => return Err(LlmfitError::Failed(why)),
        };
        let computer = read_computer(&text)?;
        let asked = KNOWN.iter().map(|model| self.needs(model));
        let mut asked = stream::iter(asked).buffered(AT_ONCE);
        let (mut models, mut unknown) = (Vec::new(), Vec::new());
        while let Some(answer) = asked.next().await {
            let (model, needs) = answer?;
            match needs {
                Some(needs) => models.extend(judge(model, &computer, &needs)),
                None => unknown.push(model.name),
            }
        }
        // It must be something about all of them, such as an option with another name.
        if unknown.len() == KNOWN.len() {
            return Err(LlmfitError::Unclear);
        }
        sort(&mut models);
        Ok(SuitedModels {
            computer,
            models,
            unknown,
        })
    }

    /// What this model needs, if llmfit can say so.
    async fn needs(
        &self,
        model: &'static AgentModel,
    ) -> Result<(&'static AgentModel, Option<Needs>), LlmfitError> {
        let context = CONTEXT.to_string();
        let name = model.in_llmfit;
        let question = ["--codes", "plan", name, "--context", &context];
        let question = [&question[..], &["--quant", model.format]].concat();
        let needs = match self.ask(&question).await? {
            Said::Refusal(_) => None,
            Said::Answer(text) => read_needs(name, &text)?,
        };
        Ok((model, needs))
    }

    async fn ask(&self, question: &[&str]) -> Result<Said, LlmfitError> {
        let mut command = Command::new(&self.bwrap);
        command.args(SANDBOX).arg(&self.program).arg("--json");
        command.args(question).env_clear().current_dir("/");
        // It gets nothing else, since there can be logins in the rest.
        for name in ["PATH", "HOME"] {
            command.envs(self.environment.get(name).map(|value| (name, value)));
        }
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        command.stderr(Stdio::piped()).kill_on_drop(true);
        let failed = |error: io::Error| LlmfitError::Failed(error.kind().to_string());
        let mut child = command.spawn().map_err(failed)?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let (text, errors) = tokio::join!(start_of(stdout), start_of(stderr));
        let (Some(text), Some(errors)) = (text.map_err(failed)?, errors.map_err(failed)?) else {
            return Err(LlmfitError::Unclear);
        };
        if child.wait().await.map_err(failed)?.success() {
            return Ok(Said::Answer(text));
        }
        if let Ok(problem) = serde_json::from_str::<Problem>(&text) {
            return Ok(Said::Refusal(reason(&problem.error.message)));
        }
        Err(match errors.trim_start().strip_prefix("bwrap: ") {
            Some(why) => LlmfitError::Sandbox(reason(why)),
            None => LlmfitError::Failed(reason(&errors)),
        })
    }
}

enum Said {
    Answer(String),
    /// Such as about a model that it doesn't know.
    Refusal(String),
}

/// Everything up to the end, or `None` if it is too much.
async fn start_of(stream: Option<impl AsyncRead + Unpin>) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    if let Some(stream) = stream {
        let read = stream.take(MOST_OUTPUT).read_to_end(&mut bytes).await?;
        if u64::try_from(read).is_ok_and(|read| read == MOST_OUTPUT) {
            return Ok(None);
        }
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

/// The last line, since that is the one that says what went wrong.
fn reason(errors: &str) -> String {
    let line = errors.lines().rfind(|line| !line.trim().is_empty());
    let line = line.unwrap_or("it gave no reason");
    cut_to(&one_line(line), LONGEST_REASON)
}

fn one_line(text: &str) -> String {
    clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Deserialize)]
struct Problem {
    error: ProblemDetails,
}

#[derive(Deserialize)]
struct ProblemDetails {
    message: String,
}

#[derive(Deserialize)]
struct SystemAnswer {
    system: SystemPart,
}

#[derive(Deserialize)]
struct SystemPart {
    total_ram_gb: f64,
    has_gpu: bool,
    gpus: Vec<GpuPart>,
}

#[derive(Deserialize)]
struct GpuPart {
    name: String,
    count: u32,
    vram_gb: Option<f64>,
    unified_memory: bool,
}

pub(super) fn read_computer(text: &str) -> Result<SeenComputer, LlmfitError> {
    let unclear = |_| LlmfitError::Unclear;
    let SystemAnswer { system } = serde_json::from_str(text).map_err(unclear)?;
    let cards = system.gpus.into_iter().filter_map(|gpu| {
        let card = SeenCard {
            name: cut_to(&one_line(&gpu.name), LONGEST_NAME),
            count: gpu.count,
            memory: gpu.vram_gb?,
        };
        Some((card, gpu.unified_memory))
    });
    let best = cards.max_by(|(one, _), (other, _)| one.memory.total_cmp(&other.memory));
    // Without its memory, it would look as if there were no card.
    if best.is_none() && system.has_gpu {
        return Err(LlmfitError::Unclear);
    }
    let (card, is_shared) = best.unzip();
    Ok(SeenComputer {
        memory: system.total_ram_gb,
        card,
        is_shared: is_shared.unwrap_or(false),
    })
}

#[derive(Deserialize)]
struct PlanAnswer {
    model_name: String,
    disk_size_gb: f64,
    run_paths: Vec<PathPart>,
}

#[derive(Deserialize)]
struct PathPart {
    path: String,
    feasible: bool,
    estimated_tps: Option<f64>,
    minimum: Option<MinimumPart>,
}

#[derive(Deserialize)]
struct MinimumPart {
    ram_gb: f64,
    vram_gb: Option<f64>,
}

/// `None` if this is about another model, since llmfit also takes a part of a name.
pub(super) fn read_needs(name: &str, text: &str) -> Result<Option<Needs>, LlmfitError> {
    let plan: PlanAnswer = serde_json::from_str(text).map_err(|_| LlmfitError::Unclear)?;
    if plan.model_name != name {
        return Ok(None);
    }
    let possible = plan.run_paths.into_iter().filter(|path| path.feasible);
    let ways: Option<Vec<_>> = possible.map(read_way).collect();
    let ways = ways.filter(|ways| !ways.is_empty());
    Ok(Some(Needs {
        file: plan.disk_size_gb,
        ways: ways.ok_or(LlmfitError::Unclear)?,
    }))
}

fn read_way(part: PathPart) -> Option<Way> {
    let minimum = part.minimum?;
    let (place, memory) = match part.path.as_str() {
        "gpu" => (ModelPlace::Card, minimum.vram_gb?),
        "cpu_offload" => (ModelPlace::Both, minimum.ram_gb),
        "cpu_only" => (ModelPlace::Memory, minimum.ram_gb),
        _ => return None,
    };
    Some(Way {
        place,
        memory,
        speed: part.estimated_tps?,
    })
}
