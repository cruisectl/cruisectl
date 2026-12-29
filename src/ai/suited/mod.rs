//! Models of Ollama that can work as agents and suit this computer. The list of models is
//! ours, and llmfit, a program that the user has to install, says what this computer can run.

mod known;
mod llmfit;
#[cfg(test)]
mod tests;

pub use known::{AgentModel, ModelList, in_gigabytes};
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

/// What llmfit sees of this computer. All sizes are in gibibytes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeenComputer {
    pub memory: f64,
    pub card: Option<SeenCard>,
}

/// The graphics card that helps the most, and those of the same kind.
#[derive(Clone, Debug, PartialEq)]
pub struct SeenCard {
    pub name: String,
    pub count: u32,
    pub memory: CardMemory,
}

/// What a graphics card has for a model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CardMemory {
    /// So many gibibytes on each card.
    Own(f64),
    /// It uses the memory of the computer.
    Shared,
    /// It does so too, but Ollama leaves it out unless the user says otherwise.
    Unused,
    /// llmfit doesn't say how much there is.
    Unknown,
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

impl Needs {
    fn way(&self, place: ModelPlace) -> Option<Way> {
        self.ways.iter().find(|way| way.place == place).copied()
    }

    /// In gibibytes, with what the file of Ollama has more than the one that llmfit counts.
    fn memory(&self, model: &AgentModel, way: Way) -> f64 {
        way.memory + (in_gibibytes(model.download) - self.file).max(0.0)
    }
}

#[derive(Debug, PartialEq)]
pub struct SuitedModel {
    pub model: AgentModel,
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
    pub unknown: Vec<String>,
    /// Which list of models this is based on.
    pub list: ModelList,
}

/// How this model runs here, if it has room. Ollama puts as much of it on the graphics card
/// as it can, so the speeds don't decide where it runs.
fn judge(model: &AgentModel, computer: &SeenComputer, needs: &Needs) -> Option<SuitedModel> {
    let places = [ModelPlace::Card, ModelPlace::Both, ModelPlace::Memory];
    let mut ways = places.into_iter().filter_map(|place| needs.way(place));
    let way = ways.find(|way| has_room(computer, needs, model, *way))?;
    let speed = match way.place {
        ModelPlace::Both => way.speed.min(speed_of_both(computer, needs, model)),
        ModelPlace::Card | ModelPlace::Memory => way.speed,
    };
    (speed >= SLOWEST).then(|| SuitedModel {
        model: model.clone(),
        place: way.place,
        speed,
    })
}

/// llmfit can take a model for one that is wholly on the card, although Ollama has no room
/// there for all of it. Each token goes through both parts, one after the other.
fn speed_of_both(computer: &SeenComputer, needs: &Needs, model: &AgentModel) -> f64 {
    let ways = [ModelPlace::Card, ModelPlace::Memory].map(|place| needs.way(place));
    let (Some(SeenCard { count, memory, .. }), [Some(fast), Some(slow)]) = (&computer.card, ways)
    else {
        return f64::INFINITY;
    };
    let CardMemory::Own(memory) = memory else {
        return f64::INFINITY;
    };
    let room = (memory - KEPT_ON_CARD).max(0.0) * f64::from(*count);
    let on_card = (room / needs.memory(model, fast)).min(1.0);
    1.0 / (on_card / fast.speed + (1.0 - on_card) / slow.speed)
}

fn has_room(computer: &SeenComputer, needs: &Needs, model: &AgentModel, way: Way) -> bool {
    let model = needs.memory(model, way);
    let usable = computer.memory * USABLE - KEPT_IN_MEMORY;
    match (way.place, &computer.card) {
        (ModelPlace::Memory, _) => model <= usable,
        (ModelPlace::Card, Some(card)) => {
            let count = f64::from(card.count);
            let model = model + KEPT_ON_CARD * count;
            match card.memory {
                CardMemory::Own(memory) => model <= memory * count && usable >= 0.0,
                CardMemory::Shared => model <= usable,
                CardMemory::Unused | CardMemory::Unknown => false,
            }
        }
        (ModelPlace::Both, Some(card)) => {
            matches!(card.memory, CardMemory::Own(memory) if memory >= SMALLEST_CARD)
                && model <= usable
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
