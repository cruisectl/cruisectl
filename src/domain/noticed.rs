//! What an agent notices outside of its own story, such as a bug elsewhere, and leaves alone.
//!
//! The user decides what becomes of it. It never says anything about the story that the agent
//! works on, so nothing in the loop may depend on it, and an answer that has it in a wrong form
//! is still an answer.
//!
//! All of it comes from an agent that has read a repo and a story, any of which can tell it what
//! to say. So it is only shown to the user, and never put into an order for another agent.

#[cfg(test)]
mod tests;

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::path::{Component, Path};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::review::Said;
use super::{FilePlace, Likeness, StoryKey};

/// Of one step. More are only counted.
pub const MOST_NOTICED: usize = 5;
/// In characters. It has to fit into a title of Jira.
pub const LONGEST_WHAT: usize = 200;
/// In characters.
pub const LONGEST_WHY: usize = 500;
/// In characters. Forms of a word have at least so many in common.
const START: usize = 3;

/// The form of the list in an answer, as a JSON Schema. What the parts mean, and that the most
/// important ones come first, the order to the agent has to say.
pub fn shape() -> Value {
    let maybe = |kind: &str| json!({ "type": [kind, "null"] });
    json!({
        "type": "array",
        "items": {
            "type": "object",
            "properties": {
                "file": maybe("string"),
                "line": maybe("integer"),
                "what": { "type": "string" },
                "why": { "type": "string" },
            },
            "required": ["file", "line", "what", "why"],
            "additionalProperties": false,
        },
    })
}

/// What an answer has, before anybody has looked whether the files are there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claims {
    claims: Vec<Claim>,
    /// How many more the answer had: too many, or in a form that nobody can read.
    pub left_out: usize,
}

#[derive(Clone, PartialEq, Eq)]
struct Claim {
    file: Claimed,
    what: Said,
    why: Option<Said>,
}

#[derive(Clone, PartialEq, Eq)]
enum Claimed {
    Nothing,
    Place(FilePlace),
    /// No file of a repo has such a name.
    NoPath,
}

/// Whether a commit has a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InCommit {
    Yes {
        /// `None` if nobody could count them.
        lines: Option<usize>,
    },
    No,
    /// Nobody could look.
    Unknown,
}

/// The step in which an agent noticed something.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub repo: String,
    pub story: StoryKey,
    pub step: Uuid,
    pub at: Timestamp,
}

/// One thing that an agent noticed. `from.step` and `nth` together say which one it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Noticed {
    pub from: Origin,
    /// Its place in the answer, from 0.
    pub nth: usize,
    pub file: NoticedFile,
    pub what: Said,
    /// Why it matters. `None` if the agent didn't say.
    pub why: Option<Said>,
}

/// The file that it is about. A path comes from an agent or from the repo, so clean it before you
/// show it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoticedFile {
    /// The agent named none.
    NotNamed,
    /// The commit has it.
    There(FilePlace),
    /// The agent named one that the commit doesn't have.
    NotThere,
    /// Nobody could look, so it may be made up.
    Unread(FilePlace),
}

impl Claims {
    /// `noticed` is that part of the answer. `null` or no such part means that the agent noticed
    /// nothing.
    pub fn read(noticed: &Value) -> Self {
        let all = match noticed {
            Value::Null => return Self::default(),
            Value::Array(all) => all,
            // It says something, but nobody knows how much.
            _ => {
                return Self {
                    claims: Vec::new(),
                    left_out: 1,
                };
            }
        };
        let claims = all.iter().filter_map(Claim::read);
        let claims: Vec<Claim> = claims.take(MOST_NOTICED).collect();
        Self {
            left_out: all.len() - claims.len(),
            claims,
        }
    }

    /// The paths of the files that somebody has to look up in the commit of the step. They come
    /// from an agent, and none of them leads out of the repo.
    pub fn paths(&self) -> Vec<&str> {
        let places = self.claims.iter().filter_map(|claim| match &claim.file {
            Claimed::Place(place) => Some(place.path.as_str()),
            Claimed::Nothing | Claimed::NoPath => None,
        });
        let paths: BTreeSet<&str> = places.collect();
        paths.into_iter().collect()
    }

    /// `look_up` gets each of the [`paths`](Self::paths).
    pub fn keep(self, from: &Origin, look_up: impl Fn(&str) -> InCommit) -> Vec<Noticed> {
        let claims = self.claims.into_iter().enumerate();
        let noticed = claims.map(|(nth, claim)| Noticed {
            from: from.clone(),
            nth,
            file: claim.file.looked_up(&look_up),
            what: claim.what,
            why: claim.why,
        });
        noticed.collect()
    }
}

impl Claim {
    fn read(claim: &Value) -> Option<Self> {
        let words = |name: &str, most| Said::cut_at(claim[name].as_str()?, most);
        let line = claim["line"].as_u64().and_then(|it| u32::try_from(it).ok());
        Some(Self {
            what: words("what", LONGEST_WHAT)?,
            why: words("why", LONGEST_WHY),
            file: Claimed::read(&claim["file"], line.filter(|line| *line > 0)),
        })
    }
}

impl Claimed {
    fn read(path: &Value, line: Option<u32>) -> Self {
        let path = match path {
            Value::Null => return Self::Nothing,
            Value::String(path) => path.trim(),
            _ => return Self::NoPath,
        };
        if path.is_empty() {
            return Self::Nothing;
        }
        match path_in_repo(path) {
            Some(path) => Self::Place(FilePlace { path, line }),
            None => Self::NoPath,
        }
    }

    fn looked_up(self, look_up: impl Fn(&str) -> InCommit) -> NoticedFile {
        let place = match self {
            Self::Nothing => return NoticedFile::NotNamed,
            Self::NoPath => return NoticedFile::NotThere,
            Self::Place(place) => place,
        };
        match look_up(&place.path) {
            InCommit::No => NoticedFile::NotThere,
            InCommit::Unknown => NoticedFile::Unread(place),
            InCommit::Yes { lines } => {
                let is_there = |line: &u32| {
                    let line = usize::try_from(*line).unwrap_or(usize::MAX);
                    lines.is_none_or(|lines| line <= lines)
                };
                NoticedFile::There(FilePlace {
                    line: place.line.filter(is_there),
                    ..place
                })
            }
        }
    }
}

/// The path as Git names it. `None` if it leads out of the repo or is the repo itself.
fn path_in_repo(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) => parts.push(name.to_str()?),
            Component::CurDir => {}
            Component::RootDir | Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

impl NoticedFile {
    /// What the agent named, if the commit has it or nobody could look.
    pub fn place(&self) -> Option<&FilePlace> {
        match self {
            Self::There(place) | Self::Unread(place) => Some(place),
            Self::NotNamed | Self::NotThere => None,
        }
    }
}

/// Puts together what may be the same, for a list in which nothing is missing: each one is in
/// exactly one group. The group that got one last comes first. In a group, the oldest one does.
///
/// All about one file of a repo is in one group. Anything else joins the group whose oldest one
/// has the most alike words. It isn't compared with the others there: one after the other, they
/// would pull what has nothing in common into a single group.
pub fn groups(all: &[Noticed]) -> Vec<Vec<&Noticed>> {
    let mut all: Vec<&Noticed> = all.iter().collect();
    all.sort_by_key(|it| (it.from.at, it.from.step, it.nth));
    let mut groups: Vec<Vec<&Noticed>> = Vec::new();
    // The oldest one of each group.
    let mut firsts: Vec<Words> = Vec::new();
    let mut by_file: HashMap<(&str, &str), usize> = HashMap::new();
    for it in all {
        let place = it.file.place();
        let file = place.map(|place| (it.from.repo.as_str(), place.path.as_str()));
        let of_file = file.and_then(|file| by_file.get(&file).copied());
        let words = Words::of(it);
        let group = of_file.or_else(|| most_alike(&words, &firsts));
        let group = group.unwrap_or(groups.len());
        if group == groups.len() {
            groups.push(Vec::new());
            firsts.push(words);
        }
        groups[group].push(it);
        by_file.extend(file.map(|file| (file, group)));
    }
    groups.sort_by_key(|group| Reverse(group.last().map(|it| (it.from.at, it.from.step, it.nth))));
    groups
}

/// The index in `firsts`. Of two that are as much alike, it is the older one.
fn most_alike(it: &Words, firsts: &[Words]) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (index, first) in firsts.iter().enumerate() {
        if let Some(score) = first.likeness(it)
            && best.is_none_or(|(_, best)| score > best)
        {
            best = Some((index, score));
        }
    }
    best.map(|(index, _)| index)
}

/// What one says, to compare it with many others.
struct Words<'a> {
    repo: &'a str,
    text: &'a str,
    /// The first letters of each word, sorted.
    starts: Vec<String>,
}

impl<'a> Words<'a> {
    fn of(it: &'a Noticed) -> Self {
        let text = it.what.as_str();
        let words = text.split(|sign: char| !sign.is_alphanumeric());
        let words = words.filter(|word| !word.is_empty());
        let start = |word: &str| word.to_lowercase().chars().take(START).collect();
        let mut starts: Vec<String> = words.map(start).collect();
        starts.sort_unstable();
        Self {
            repo: &it.from.repo,
            text,
            starts,
        }
    }

    /// `None` if they aren't alike.
    fn likeness(&self, other: &Self) -> Option<f64> {
        if self.repo != other.repo {
            return None;
        }
        // Comparing every letter of hundreds with each other takes seconds.
        if !self.shares_words(other) {
            return None;
        }
        let likeness = Likeness::of(self.text, other.text);
        likeness.is_similar().then(|| likeness.score())
    }

    /// Whether a quarter of their words begin the same way. [`Likeness`] wants half of them, but
    /// leaves out the small ones.
    fn shares_words(&self, other: &Self) -> bool {
        let mut others = other.starts.iter().peekable();
        let is_shared = |start: &&String| {
            while others.next_if(|other| other < start).is_some() {}
            others.next_if_eq(start).is_some()
        };
        let shared = self.starts.iter().filter(is_shared).count();
        let all = self.starts.len() + other.starts.len();
        2 * shared * 4 >= all
    }
}

impl fmt::Debug for Claim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Claim(***)")
    }
}

impl fmt::Debug for Noticed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Noticed")
            .field("from", &self.from)
            .field("nth", &self.nth)
            .field("file", &self.file)
            .finish_non_exhaustive()
    }
}

/// Leaves out the path, because it can come from an agent.
impl fmt::Debug for NoticedFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotNamed => "NotNamed",
            Self::There(_) => "There(***)",
            Self::NotThere => "NotThere",
            Self::Unread(_) => "Unread(***)",
        })
    }
}
