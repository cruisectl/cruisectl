//! Models of Ollama that can work as agents and suit this computer. The list of models is
//! ours, and llmfit, a program that the user has to install, says what this computer can run.

mod llmfit;
#[cfg(test)]
mod tests;

pub use llmfit::{LlmfitError, suited_models};

/// How much a model has to keep in mind here, the same as an agent needs.
const CONTEXT: u64 = super::local::ENOUGH_TOKENS;
/// The same unit as in llmfit.
const GIBIBYTE: f64 = 1024.0 * 1024.0 * 1024.0;
/// In gibibytes, for each graphics card: what Ollama and the screen need there.
const KEPT_ON_CARD: f64 = 1.5;
/// In gibibytes. Beside the model, Ollama and the agent took this much normal memory.
const KEPT_IN_MEMORY: f64 = 10.0;
/// The part of the normal memory that can be used, so that the computer stays usable.
const USABLE: f64 = 0.9;
/// In gibibytes. A smaller graphics card doesn't help a model that doesn't fit on it.
const SMALLEST_CARD: f64 = 2.0;
/// In tokens a second. An agent with a slower model needs hours for a small story.
const FAST: f64 = 10.0;
/// In tokens a second. With less, one answer takes longer than cruisectl waits for it.
const SLOWEST: f64 = 2.0;

/// A model of Ollama that can use tools and keep [`CONTEXT`] in mind.
#[derive(Debug, PartialEq, Eq)]
pub struct AgentModel {
    /// What Ollama calls it.
    pub name: &'static str,
    /// The size of the download in bytes.
    pub download: u64,
    /// In billions, rounded down.
    parameters: u64,
    /// What llmfit calls it.
    in_llmfit: &'static str,
    /// How its numbers are stored, in the words of llmfit.
    format: &'static str,
}

impl AgentModel {
    /// The size of the download in the unit that Ollama shows.
    #[expect(clippy::cast_precision_loss, reason = "a few bytes don't count")]
    pub fn gigabytes(&self) -> f64 {
        self.download as f64 / 1e9
    }

    /// Whether an agent with it often needs help.
    pub fn is_small(&self) -> bool {
        super::local::is_small(self.parameters)
    }

    #[cfg(test)]
    pub const fn made_up(name: &'static str, download: u64, parameters: u64) -> Self {
        model(name, download, parameters, "Some/Body", "Q4_K_M")
    }
}

const fn model(
    name: &'static str,
    download: u64,
    parameters: u64,
    in_llmfit: &'static str,
    format: &'static str,
) -> AgentModel {
    AgentModel {
        name,
        download,
        parameters,
        in_llmfit,
        format,
    }
}

/// The biggest first. The sizes are those of Ollama's registry, and its pages say which
/// models can use tools.
const KNOWN: [AgentModel; 13] = [
    model(
        "gpt-oss:120b",
        65_369_819_443,
        116,
        "openai/gpt-oss-120b",
        "MXFP4",
    ),
    model(
        "qwen3-coder-next:latest",
        51_741_611_333,
        79,
        "Qwen/Qwen3-Coder-Next",
        "Q4_K_M",
    ),
    model(
        "qwen4:35b-a3b",
        36_981_025_185,
        56,
        "Qwen/Qwen4-35B-A3B",
        "Q4_K_M",
    ),
    model(
        "nemotron-3.5-lightning:30b",
        25_430_749_137,
        31,
        "nvidia/NVIDIA-Nemotron-3.5-Lightning-30B-A3B-BF16",
        "Q4_K_M",
    ),
    model(
        "qwen3.6:35b",
        22_621_314_161,
        35,
        "Qwen/Qwen3.6-35B-A3B",
        "Q4_K_M",
    ),
    model(
        "muse-glimmer-1.5:30b",
        19_234_564_456,
        29,
        "meta-models/Muse-Glimmer-1.5-30B",
        "Q4_K_M",
    ),
    model(
        "qwen3-coder:30b",
        18_556_700_222,
        30,
        "Qwen/Qwen3-Coder-30B-A3B-Instruct",
        "Q4_K_M",
    ),
    model(
        "qwen3.8:27b",
        17_741_871_939,
        27,
        "Qwen/Qwen3.8-27B",
        "Q4_K_M",
    ),
    model(
        "devstral-small-2:24b",
        15_177_373_679,
        24,
        "mistralai/Devstral-Small-2-24B-Instruct-2512",
        "Q4_K_M",
    ),
    model(
        "gpt-oss:20b",
        13_793_441_427,
        20,
        "openai/gpt-oss-20b",
        "MXFP4",
    ),
    model("qwen3.5:9b", 6_550_825_373, 9, "Qwen/Qwen3.5-9B", "Q4_K_M"),
    model(
        "mimo-v2.6:9b",
        6_550_810_853,
        9,
        "XiaomiMiMo/MiMo-V2.6-Distill-Qwen-9B",
        "Q4_K_M",
    ),
    model("qwen3.5:4b", 3_324_173_757, 4, "Qwen/Qwen3.5-4B", "Q4_K_M"),
];

/// What llmfit sees of this computer. All sizes are in gibibytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeenComputer {
    pub memory: f64,
    pub card: Option<SeenCard>,
    /// Whether the graphics card has no memory of its own.
    pub is_shared: bool,
}

/// The graphics card with the most memory, and those of the same kind.
#[derive(Clone, Debug, PartialEq)]
pub struct SeenCard {
    pub name: String,
    pub count: u32,
    /// Of each one.
    pub memory: f64,
}

/// Where a model runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelPlace {
    Card,
    /// A part of it on the graphics card, the rest in the normal memory.
    Both,
    Memory,
}

/// What llmfit says about one model in one place.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Way {
    place: ModelPlace,
    /// In gibibytes, of the memory in this place. For both, all of it is normal memory.
    memory: f64,
    /// In tokens a second.
    speed: f64,
}

/// What llmfit says about one model.
#[derive(Clone, Debug, Default, PartialEq)]
struct Needs {
    /// In gibibytes. llmfit counts another file than the one of Ollama.
    file: f64,
    ways: Vec<Way>,
}

#[derive(Debug, PartialEq)]
pub struct SuitedModel {
    pub model: &'static AgentModel,
    pub place: ModelPlace,
    /// In tokens a second.
    pub speed: f64,
}

impl SuitedModel {
    pub fn is_slow(&self) -> bool {
        self.speed < FAST
    }
}

#[derive(Debug, PartialEq)]
pub struct SuitedModels {
    pub computer: SeenComputer,
    /// The best guess first.
    pub models: Vec<SuitedModel>,
    /// Those that this llmfit can't judge, so nobody can say whether they suit.
    pub unknown: Vec<&'static str>,
}

/// The fastest way in which this model runs here, if there is one.
fn judge(
    model: &'static AgentModel,
    computer: &SeenComputer,
    needs: &Needs,
) -> Option<SuitedModel> {
    let ways = needs.ways.iter();
    let ways = ways.filter(|way| way.speed >= SLOWEST && has_room(computer, needs, model, **way));
    let best = ways.max_by(|one, other| one.speed.total_cmp(&other.speed))?;
    Some(SuitedModel {
        model,
        place: best.place,
        speed: best.speed,
    })
}

fn has_room(computer: &SeenComputer, needs: &Needs, model: &AgentModel, way: Way) -> bool {
    let whole_file = in_gibibytes(model.download);
    let model = way.memory + (whole_file - needs.file).max(0.0);
    let usable = computer.memory * USABLE - KEPT_IN_MEMORY;
    match (way.place, &computer.card) {
        (ModelPlace::Memory, _) => model <= usable,
        (ModelPlace::Card, Some(card)) => {
            let count = f64::from(card.count);
            let model = model + KEPT_ON_CARD * count;
            if computer.is_shared {
                model <= usable
            } else {
                model <= card.memory * count && usable >= 0.0
            }
        }
        (ModelPlace::Both, Some(card)) => {
            !computer.is_shared && card.memory >= SMALLEST_CARD && model <= usable
        }
        (ModelPlace::Card | ModelPlace::Both, None) => false,
    }
}

#[expect(clippy::cast_precision_loss, reason = "a few bytes don't count")]
fn in_gibibytes(bytes: u64) -> f64 {
    bytes as f64 / GIBIBYTE
}

/// Those that are fast enough come first, and of these the biggest. A slow one is better the
/// faster it is.
fn sort(models: &mut [SuitedModel]) {
    models.sort_by(|one, other| {
        one.is_slow().cmp(&other.is_slow()).then_with(|| {
            if one.is_slow() {
                other.speed.total_cmp(&one.speed)
            } else {
                other.model.download.cmp(&one.model.download)
            }
        })
    });
}
