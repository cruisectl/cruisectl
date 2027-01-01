//! What an agent notices outside of its own story, such as a bug elsewhere, and leaves alone.
//!
//! The user decides what becomes of it. It isn't meant for flaws of the agent's own story, but
//! nobody checks that. Nothing in the loop may depend on it, and an answer that has it in a wrong
//! form is still an answer.
//!
//! All of it comes from an agent that has read a repo and a story, any of which can tell it what
//! to say. So it is only shown to the user, and never put into an order for another agent.

mod page;
mod story;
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

use super::likeness::{OneOfMany, tidy};
use super::review::Said;
use super::{FilePlace, StoryKey};
use crate::clean::clean;

pub use page::{MOST_SHOWN, NoticedId, NoticedPage, NoticedPutAway, NoticedStoryGap};
pub use story::{NoticedPart, NoticedStory, named};

/// Of one step. More are only counted.
pub const MOST_NOTICED: usize = 5;
/// In characters. It has to fit into a title of Jira.
pub const LONGEST_WHAT: usize = 200;
/// In characters.
pub const LONGEST_WHY: usize = 500;
/// In characters. No path is so long.
const LONGEST_PATH: usize = 500;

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claims {
    claims: Vec<Claim>,
    /// How many more the answer had: too many, or in a form that nobody can read. Show it, or the
    /// user thinks that this is all. `None` if it had no list, so that there can be any number.
    pub left_out: Option<usize>,
}

#[derive(Clone, PartialEq, Eq)]
struct Claim {
    nth: usize,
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
    /// The site of Jira that has the story, in lowercase, as for
    /// [`WorkRecord`](super::numbers::WorkRecord). Another one can have the same key.
    pub site: Option<String>,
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

/// That a step has told more than what is kept of it. Show it beside the others, or the user
/// thinks that they are all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticedGap {
    pub from: Origin,
    /// How many more. `None` if nobody could read the list, so that there can be any number.
    pub left_out: Option<usize>,
}

/// What a step has told, to be saved with its end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepNoticed {
    pub noticed: Vec<Noticed>,
    pub gap: Option<NoticedGap>,
}

impl Claims {
    /// `noticed` is that part of the answer. If it is no list, also if it isn't there, nobody
    /// knows whether the agent noticed anything, and the user has to see that. It is no reason to
    /// refuse the rest of the answer.
    ///
    /// `hide` takes the secrets out of a text. It gets each one as it is kept, only not cut yet.
    pub fn read(noticed: &Value, hide: impl Fn(&str) -> String) -> Self {
        let Some(all) = noticed.as_array() else {
            return Self {
                claims: Vec::new(),
                left_out: None,
            };
        };
        let claims = all.iter().enumerate();
        let claims = claims.filter_map(|(nth, claim)| Claim::read(nth, claim, &hide));
        let claims: Vec<Claim> = claims.take(MOST_NOTICED).collect();
        Self {
            left_out: Some(all.len() - claims.len()),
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
        let noticed = self.claims.into_iter().map(|claim| Noticed {
            from: from.clone(),
            nth: claim.nth,
            file: claim.file.looked_up(&look_up),
            what: claim.what,
            why: claim.why,
        });
        noticed.collect()
    }
}

impl Claim {
    fn read(nth: usize, claim: &Value, hide: impl Fn(&str) -> String) -> Option<Self> {
        let words = |name: &str, most| Said::hidden_and_cut_at(claim[name].as_str()?, most, &hide);
        let line = claim["line"].as_u64().and_then(|it| u32::try_from(it).ok());
        Some(Self {
            nth,
            what: words("what", LONGEST_WHAT)?,
            why: words("why", LONGEST_WHY),
            file: Claimed::read(&claim["file"], line.filter(|line| *line > 0), &hide),
        })
    }
}

impl Claimed {
    fn read(path: &Value, line: Option<u32>, hide: impl Fn(&str) -> String) -> Self {
        let path = match path {
            Value::Null => return Self::Nothing,
            Value::String(path) => clean(path),
            _ => return Self::NoPath,
        };
        let path = path.trim();
        if path.is_empty() {
            return Self::Nothing;
        }
        // Without the line a secret can lose its end, and in order a path can become one.
        let path = hide(path);
        let (path, at_end) = without_line(&path);
        match path_in_repo(path) {
            Some(path) => Self::Place(FilePlace {
                path: hide(&path),
                line: line.or(at_end),
            }),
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

/// The path without what tools put behind it, such as `:12`, `:12:5` or `:12-20`, and the line.
fn without_line(path: &str) -> (&str, Option<u32>) {
    let is_place = |end: &str| {
        let has_other = end.contains(|sign: char| !sign.is_ascii_digit() && sign != '-');
        !has_other && !end.starts_with('-')
    };
    let mut found = (path, None);
    for _ in 0..2 {
        let Some((path, end)) = found.0.rsplit_once(':').filter(|(_, end)| is_place(end)) else {
            break;
        };
        let line = end.split('-').next().and_then(|line| line.parse().ok());
        found = (path, line.filter(|line| *line > 0));
    }
    found
}

/// The path as Git names it. `None` if it leads out of the repo, is the repo itself or is too
/// long. A part of a long one could be another file.
pub(super) fn path_in_repo(path: &str) -> Option<String> {
    if path.chars().nth(LONGEST_PATH).is_some() {
        return None;
    }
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
/// The oldest one decides what a group is about: the others are about the same file of the repo,
/// or say nearly the same. One that says it about another file doesn't bring along what else is
/// said about that file, and no later one is compared with it. Else they would pull, one after
/// the other, what has nothing in common into a single group.
///
/// Hundreds take some milliseconds, but an agent could make up texts for which they take seconds.
/// So don't call it where the engine or the screen has to wait for it.
pub fn groups(all: &[Noticed]) -> Vec<Vec<&Noticed>> {
    let mut all: Vec<&Noticed> = all.iter().collect();
    all.sort_by_key(|it| (it.from.at, it.from.step, it.nth));
    let texts: Vec<String> = all.iter().map(|it| tidy(it.what.as_str())).collect();
    let mut groups: Vec<Group> = Vec::new();
    let mut by_file: HashMap<(&Option<String>, &str, &str), usize> = HashMap::new();
    for (it, text) in all.into_iter().zip(&texts) {
        let place = it.file.place();
        let file = place.map(|place| (&it.from.site, it.from.repo.as_str(), place.path.as_str()));
        let words = OneOfMany::of(text);
        let of_file = file.and_then(|file| by_file.get(&file).copied());
        if let Some(index) = of_file.or_else(|| most_alike(it, &words, &groups)) {
            groups[index].all.push(it);
            continue;
        }
        by_file.extend(file.map(|file| (file, groups.len())));
        let all = vec![it];
        groups.push(Group { all, words });
    }
    let mut groups: Vec<Vec<&Noticed>> = groups.into_iter().map(|group| group.all).collect();
    groups.sort_by_key(|group| Reverse(group.last().map(|it| (it.from.at, it.from.step, it.nth))));
    groups
}

struct Group<'a, 't> {
    /// The oldest one first.
    all: Vec<&'a Noticed>,
    /// Those of the oldest one.
    words: OneOfMany<'t>,
}

/// Two sites can have a repo in common, but a story can only be linked at its own.
fn is_same_place(a: &Noticed, b: &Noticed) -> bool {
    (&a.from.site, &a.from.repo) == (&b.from.site, &b.from.repo)
}

/// The index of the group. Of two that are as much alike, it is the older one.
fn most_alike(it: &Noticed, words: &OneOfMany, groups: &[Group]) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (index, group) in groups.iter().enumerate() {
        if is_same_place(group.all[0], it)
            && let Some(score) = group.words.likeness(words)
            && best.is_none_or(|(_, best)| score > best)
        {
            best = Some((index, score));
        }
    }
    best.map(|(index, _)| index)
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
