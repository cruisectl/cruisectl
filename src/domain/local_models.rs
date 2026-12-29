//! Models of Ollama that suit this computer as agents, and what to say about them.

use serde::{Deserialize, Serialize};

/// How many tokens an agent should be able to keep in mind, as Ollama's guide says.
pub const ENOUGH_TOKENS: u64 = 64_000;
/// In tokens a second. An agent with a slower model needs hours for a small story.
const FAST: f64 = 10.0;

pub const SMALL: &str =
    "Small: agents with these models often need your help, even in a small story.";
pub const SLOW: &str = "Slow: even a small story can take hours.";
pub const ESTIMATES: &str = "The speeds are estimates, based on llmfit, and can be much lower.";
pub const NONE_SUITS: &str =
    "None of the models that cruisectl knows for agents suits this computer.";
pub const ANY_MODEL: &str = "You can also name any model of Ollama in your settings: agents = [\"opencode: ollama/<model>\"]";

/// What llmfit sees of this computer. All sizes are in gibibytes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SeenComputer {
    pub memory: f64,
    pub card: Option<SeenCard>,
}

/// The graphics card that helps the most, and those of the same kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeenCard {
    pub name: String,
    pub count: u32,
    pub memory: CardMemory,
}

/// What a graphics card has for a model.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelPlace {
    Card,
    /// A part of it on the graphics card, the rest in the normal memory.
    Both,
    Memory,
}

/// Which list of models was used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelList {
    Newest,
    /// The one that came with cruisectl, because GitHub couldn't be reached.
    NotLoaded,
    /// The same, because the newest one is made for another version of cruisectl.
    NotUnderstood,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SuitedModel {
    /// What Ollama calls it.
    pub name: String,
    /// The size of the download in bytes.
    pub download: u64,
    /// Whether an agent with it often needs help.
    pub is_small: bool,
    pub place: ModelPlace,
    /// In tokens a second.
    pub speed: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SuitedModels {
    pub computer: SeenComputer,
    /// The best guess first.
    pub models: Vec<SuitedModel>,
    /// Those that this llmfit can't judge, so nobody can say whether they suit.
    pub unknown: Vec<String>,
    /// Which list of models this is based on.
    pub list: ModelList,
}

/// What a window shows about them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelsPage {
    pub found: SuitedModels,
    /// What downloads one of them, in a terminal. It has the profile.
    pub command: String,
}

impl SeenComputer {
    /// What the list is based on, so that the user notices a card that llmfit has missed.
    pub fn words(&self) -> String {
        let memory = gigabytes(self.memory);
        let card = self.card.as_ref();
        let card = card.map_or_else(|| " and no graphics card".into(), SeenCard::words);
        format!("llmfit sees {memory} of memory{card}")
    }
}

impl SeenCard {
    fn words(&self) -> String {
        let Self { name, count, .. } = self;
        match self.memory {
            CardMemory::Own(size) => {
                let size = gigabytes(size);
                if *count == 1 {
                    format!(" and a graphics card with {size}: {name}")
                } else {
                    format!(" and {count} graphics cards with {size} each: {name}")
                }
            }
            CardMemory::Shared => format!(", which the graphics card shares: {name}"),
            CardMemory::Unused => format!(
                " and integrated graphics: {name}\n\
                 Ollama doesn't use them by default, so only the memory counts here."
            ),
            CardMemory::Unknown => format!(
                " and a graphics card: {name}\n\
                 llmfit can't tell how much memory this card has, so only the computer's memory \
                 counts here."
            ),
        }
    }
}

impl ModelPlace {
    pub fn words(self) -> &'static str {
        match self {
            Self::Card => "graphics card",
            Self::Both => "graphics card and memory",
            Self::Memory => "memory",
        }
    }
}

impl ModelList {
    /// Whether new models can be missing.
    pub fn problem(self) -> Option<&'static str> {
        match self {
            Self::Newest => None,
            Self::NotLoaded => Some(
                "cruisectl couldn't load the newest list of models from GitHub, so this is the \
                 one that came with it. New models can be missing.",
            ),
            Self::NotUnderstood => Some(
                "cruisectl doesn't understand the newest list of models on GitHub, so this is \
                 the one that came with it. Update cruisectl to see new models.",
            ),
        }
    }
}

impl SuitedModel {
    pub fn is_slow(&self) -> bool {
        self.speed < FAST
    }

    /// The size of the download.
    pub fn size(&self) -> String {
        format!("{:.1} GB", in_gigabytes(self.download))
    }

    /// What is bad about it, in a word or two. Empty if nothing is.
    pub fn note(&self) -> String {
        let small = self.is_small.then_some("small");
        let slow = self.is_slow().then_some("slow");
        let notes: Vec<_> = small.into_iter().chain(slow).collect();
        notes.join(", ")
    }

    /// What stands for it in the settings of a repo.
    pub fn entry(&self) -> String {
        format!("agents = [\"opencode: ollama/{}\"]", self.name)
    }
}

impl SuitedModels {
    /// What isn't in the list although it could suit.
    pub fn not_judged(&self) -> Option<String> {
        let (last, others) = self.unknown.split_last()?;
        let (names, they) = if others.is_empty() {
            (last.clone(), "it isn't in the list. Update llmfit.")
        } else {
            let names = format!("{} and {last}", others.join(", "));
            (names, "they aren't in the list. Update llmfit.")
        };
        Some(format!("Your llmfit can't judge {names}, so {they}"))
    }
}

/// In the unit that Ollama shows.
#[expect(clippy::cast_precision_loss, reason = "a few bytes don't count")]
pub fn in_gigabytes(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

/// A small size with one digit behind the point, unless that is a zero.
fn gigabytes(size: f64) -> String {
    let digits = usize::from(size < 9.95 && (size - size.round()).abs() >= 0.05);
    format!("{size:.digits$} GB")
}
