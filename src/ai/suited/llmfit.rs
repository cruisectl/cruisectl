//! Asks llmfit. It gets no network, so that it can't send anything about this computer.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::time::timeout;

use super::known::{KnownModels, newest};
use super::{AgentModel, CONTEXT, Needs, Way, judge, sort};
use crate::ai::Environment;
use crate::clean::{clean, cut_to};
use crate::domain::local_models::{CardMemory, ModelPlace, SeenCard, SeenComputer, SuitedModels};
use crate::pty::{find_bwrap, socket_filter};

const COMMAND: &str = "llmfit";
/// For all questions together. Each one takes less than a second.
const PATIENCE: Duration = Duration::from_secs(60);
/// In bytes. An answer has a few thousand.
const MOST_OUTPUT: u64 = 256 * 1024;
/// In characters, of the reason why it failed.
const LONGEST_REASON: usize = 160;
/// In characters, of the name of a graphics card.
const LONGEST_NAME: usize = 60;
/// In gibibytes or in tokens a second. No computer has more, so it must be something else.
const MOST: f64 = 100_000.0;
const MOST_CARDS: u32 = 64;
/// It sees the whole computer, or it couldn't say what there is, but it can't change or send
/// anything. Whatever it starts ends with it. The filter is for the sockets of programs that
/// run outside, since a read-only folder doesn't stop anybody from talking to them.
const SANDBOX: [&str; 18] = [
    "--unshare-net",
    "--unshare-pid",
    "--unshare-ipc",
    "--die-with-parent",
    "--new-session",
    "--cap-drop",
    "ALL",
    "--seccomp",
    "3",
    "--ro-bind",
    "/",
    "/",
    "--proc",
    "/proc",
    "--dev",
    "/dev",
    "--chdir",
    "/",
];
/// Opens the filter, which is the first argument.
const WITH_FILTER: &str = r#"exec 3<"$1" && shift && exec "$@""#;
/// Beside those whose name begins with `nvidia`. All else in `/dev` is hidden, such as the
/// terminal of the user.
const CARDS: [&str; 3] = ["dri", "kfd", "dxg"];
/// Shared graphics that Ollama uses by itself: all of NVIDIA, and those of AMD's Ryzen AI
/// Max. Its `integratedGPUAllowedByDefault` says so. It names only the chip of the latter,
/// which has these graphics.
const USED_IF_SHARED: [&str; 4] = ["NVIDIA", "8060S", "8050S", "8040S"];
/// How an older llmfit begins what is wrong.
const OLD_PROBLEM: &str = "Error: ";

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
    #[error(
        "cruisectl doesn't understand what llmfit says. It needs llmfit 1.1.17 or newer. If \
         yours is, update cruisectl."
    )]
    Unclear,
}

impl LlmfitError {
    /// With what llmfit is for and how to get it, if that is what the user needs now.
    pub fn in_full(&self) -> String {
        let install = match self {
            Self::NotInstalled => {
                " cruisectl asks it which models suit this computer. \
                 How to install it: https://github.com/AlexsJones/llmfit"
            }
            _ => "",
        };
        format!("{self}{install}")
    }
}

/// Asks llmfit which of our models suit this computer.
pub async fn suited_models(environment: &Environment) -> Result<SuitedModels, LlmfitError> {
    suited_within(PATIENCE, environment, newest()).await
}

pub(super) async fn suited_within(
    patience: Duration,
    environment: &Environment,
    known: impl Future<Output = KnownModels>,
) -> Result<SuitedModels, LlmfitError> {
    let program = environment.find(COMMAND);
    let llmfit = Llmfit {
        environment,
        program: program.ok_or(LlmfitError::NotInstalled)?,
        bwrap: find_bwrap().ok_or(LlmfitError::NoSandbox)?,
    };
    // Without llmfit, nobody needs the list, so it isn't loaded before.
    let known = known.await;
    let list = timeout(patience, llmfit.list(known)).await;
    list.map_err(|_| LlmfitError::TooSlow)?
}

struct Llmfit<'a> {
    environment: &'a Environment,
    program: PathBuf,
    bwrap: PathBuf,
}

impl Llmfit<'_> {
    async fn list(&self, known: KnownModels) -> Result<SuitedModels, LlmfitError> {
        let text = match self.ask(&["system"]).await? {
            Said::Answer(text) => text,
            Said::Refusal(why) => return Err(LlmfitError::Failed(why)),
        };
        let computer = read_computer(&text)?;
        let (mut models, mut unknown) = (Vec::new(), Vec::new());
        let mut problem = None;
        // One after the other: each time, llmfit measures how fast the memory is, and several
        // at once would slow each other down.
        for model in &known.models {
            match self.needs(model).await {
                Ok(Some(needs)) => models.extend(judge(model, &computer, &needs)),
                Ok(None) => unknown.push(model.name.clone()),
                // It can be about this model only.
                Err(error) => {
                    unknown.push(model.name.clone());
                    problem.get_or_insert(error);
                }
            }
        }
        // It must be something about all of them, such as an option with another name.
        if unknown.len() == known.models.len() {
            return Err(problem.unwrap_or(LlmfitError::Unclear));
        }
        sort(&mut models);
        Ok(SuitedModels {
            computer,
            models,
            unknown,
            list: known.list,
        })
    }

    /// What this model needs, if llmfit can say so.
    async fn needs(&self, model: &AgentModel) -> Result<Option<Needs>, LlmfitError> {
        let context = CONTEXT.to_string();
        let name = model.in_llmfit.as_str();
        let question = [
            "plan",
            name,
            "--context",
            &context,
            "--quant",
            &model.format,
        ];
        match self.ask(&question).await? {
            Said::Refusal(_) => Ok(None),
            Said::Answer(text) => read_needs(name, &text),
        }
    }

    async fn ask(&self, question: &[&str]) -> Result<Said, LlmfitError> {
        let failed = |error: io::Error| LlmfitError::Failed(error.kind().to_string());
        let filter = socket_filter().map_err(failed)?;
        let filter = filter.ok_or_else(|| {
            LlmfitError::Sandbox("sockets can't be closed on this kind of processor".into())
        })?;
        let mut command = Command::new("/bin/sh");
        command.args(["-c", WITH_FILTER, "sh"]).arg(filter);
        command.arg(&self.bwrap).args(SANDBOX).args(cards());
        command.arg("--").arg(&self.program).arg("--json");
        command.args(question).env_clear().current_dir("/");
        // It gets nothing else, since there can be logins in the rest.
        for name in ["PATH", "HOME"] {
            command.envs(self.environment.get(name).map(|value| (name, value)));
        }
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        command.stderr(Stdio::piped()).kill_on_drop(true);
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
        let errors = errors.trim_start();
        if let Some(why) = errors.strip_prefix(OLD_PROBLEM) {
            return Ok(Said::Refusal(reason(why)));
        }
        Err(match errors.strip_prefix("bwrap: ") {
            Some(why) => LlmfitError::Sandbox(reason(why)),
            None => LlmfitError::Failed(reason(errors)),
        })
    }
}

/// Opens the devices of graphics cards, and no others.
fn cards() -> Vec<OsString> {
    let devices = Path::new("/dev").read_dir().into_iter().flatten().flatten();
    let is_card = |name: &str| name.starts_with("nvidia") || CARDS.contains(&name);
    let cards = devices.filter(|device| device.file_name().to_str().is_some_and(is_card));
    let bind = |path: PathBuf| ["--dev-bind".into(), path.clone().into(), path.into()];
    cards.flat_map(|card| bind(card.path())).collect()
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
    let cards = system.gpus.iter().map(read_card);
    let cards = cards.collect::<Option<Vec<_>>>();
    let cards = cards.ok_or(LlmfitError::Unclear)?;
    let card = cards.into_iter().max_by(|one, other| {
        let (one, other) = (use_of(one.memory), use_of(other.memory));
        one.0.cmp(&other.0).then(one.1.total_cmp(&other.1))
    });
    let memory = possible(system.total_ram_gb).filter(|memory| *memory > 0.0);
    match memory {
        // Else it would look as if there were no card.
        Some(memory) if card.is_some() || !system.has_gpu => Ok(SeenComputer { memory, card }),
        _ => Err(LlmfitError::Unclear),
    }
}

/// `None` if a number can't be.
fn read_card(gpu: &GpuPart) -> Option<SeenCard> {
    let memory = match gpu.vram_gb {
        _ if gpu.unified_memory => {
            let is_used = USED_IF_SHARED.iter().any(|name| gpu.name.contains(name));
            if is_used {
                CardMemory::Shared
            } else {
                CardMemory::Unused
            }
        }
        Some(memory) => CardMemory::Own(possible(memory)?),
        None => CardMemory::Unknown,
    };
    (1..=MOST_CARDS).contains(&gpu.count).then(|| SeenCard {
        name: cut_to(&one_line(&gpu.name), LONGEST_NAME),
        count: gpu.count,
        memory,
    })
}

/// How much a card helps, to compare it with others.
fn use_of(memory: CardMemory) -> (u8, f64) {
    match memory {
        CardMemory::Own(memory) => (3, memory),
        CardMemory::Shared => (2, 0.0),
        CardMemory::Unknown => (1, 0.0),
        CardMemory::Unused => (0, 0.0),
    }
}

/// A size or a speed, if there can be one like that.
fn possible(number: f64) -> Option<f64> {
    (0.0..=MOST).contains(&number).then_some(number)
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
    let paths = plan.run_paths.into_iter().filter(|path| path.feasible);
    let ways: Option<Vec<_>> = paths.map(read_way).collect();
    let ways = ways.filter(|ways| !ways.is_empty());
    let needs = possible(plan.disk_size_gb).zip(ways);
    let needs = needs.map(|(file, ways)| Needs { file, ways });
    needs.map(Some).ok_or(LlmfitError::Unclear)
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
        memory: possible(memory)?,
        speed: possible(part.estimated_tps?)?,
    })
}
