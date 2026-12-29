//! How well agents get on with stories by themselves.
//!
//! All figures come from one small [`WorkRecord`] for each work, which has no text of a
//! story or of an agent. What nobody knows is never counted as zero: it is left out of a
//! middle, and a sum with it is "at least".

use std::collections::BTreeMap;
use std::ops::Range;

use jiff::Timestamp;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

mod corrected;
mod figures;
mod page;
mod stop;
#[cfg(test)]
mod tests;

pub use corrected::{CleanPoint, PrCommit, PrCommits, WorkCommits};
pub use figures::{Figures, Middle, Reason, Share, Total};
pub use page::NumbersPage;
pub use stop::StopKind;

use self::figures::Tries;
use super::StoryKey;
use super::work::{Spent, WorkId};

/// What is kept of a work once the work itself is forgotten. There is none before its first
/// step: a story that only waits in the queue tells nothing about an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkRecord {
    pub work: WorkId,
    /// The host name of Jira or GitHub in small letters, as in the settings, since another site
    /// can have a story with the same key.
    #[serde(default)]
    pub site: Option<String>,
    pub story: StoryKey,
    pub repo: String,
    #[serde(default)]
    pub ran: Ran,
    /// When its first step began. `None` only if nobody knows.
    #[serde(default)]
    pub began: Option<Timestamp>,
    /// `None` as long as it isn't over.
    #[serde(default)]
    pub end: Option<End>,
    #[serde(default)]
    pub stops: Vec<Stop>,
    /// Whether these are all of them. A work can be older than its record.
    #[serde(default)]
    pub has_all_stops: bool,
    /// How many rounds of fixes by an agent have begun, also those from before the user allowed
    /// more. The round of the work itself begins again at 0 then. Only what GitHub shows and
    /// what the user asks for begins one: a fix because our own tests are red, or because the
    /// agent has weakened a check, belongs to the round before it.
    #[serde(default)]
    pub rounds: Option<u32>,
    #[serde(default)]
    pub spent: Option<Spent>,
    #[serde(default, deserialize_with = "known_or_default")]
    pub corrected: Corrected,
}

/// Who has built it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Ran {
    /// The program, as it is called in a terminal.
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default, deserialize_with = "known_or_default")]
    pub model: Model,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Model {
    Named(String),
    /// The settings name none, so the program has chosen it.
    ByProgram,
    /// It was changed on the way, or nobody knows which one ran in between. So the work tells
    /// nothing about any of them.
    Several,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    pub how: Ending,
    /// `None` if nobody knows.
    #[serde(default)]
    pub at: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ending {
    Merged,
    /// By the user.
    Dropped,
    /// Somebody closed the pull request on GitHub after the team had got it.
    ClosedWithTeam,
}

/// One time that a work did nothing until the user acted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    #[serde(deserialize_with = "known_or_default")]
    pub kind: StopKind,
    pub at: Timestamp,
}

/// A newer version can have saved something that this one doesn't know. The rest of the record
/// still counts then.
fn known_or_default<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + DeserializeOwned,
{
    let saved = Value::deserialize(from)?;
    Ok(serde_json::from_value(saved).unwrap_or_default())
}

/// What people still did to a pull request after cruisectl had called it clean.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corrected {
    /// Nobody could read any of it.
    #[default]
    Unknown,
    /// cruisectl has never called it clean.
    NeverClean,
    Known {
        commits: u32,
        conversations: u32,
        /// How often the user sent it back to the agent.
        #[serde(default, skip_serializing_if = "is_zero")]
        sent_back: u32,
        /// Whether these are all, since a part may not have been readable.
        is_all: bool,
    },
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde wants it so")]
fn is_zero(number: &u32) -> bool {
    *number == 0
}

/// Which works count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Filter {
    /// `None` for all repos.
    pub repo: Option<String>,
    /// `None` for all the time.
    pub period: Option<Range<Timestamp>>,
}

/// The figures of all works that count, and of each program and model.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Numbers {
    pub all: Figures,
    /// By name. Which one is better is for the user to say. If another one has tried a story
    /// before, that counts only in `all` and among those that this other one has dropped.
    pub by_agent: Vec<(Ran, Figures)>,
}

impl Numbers {
    pub fn of(records: &[WorkRecord], filter: &Filter) -> Self {
        let is_in = |record: &&WorkRecord| {
            let repo = filter.repo.as_ref();
            repo.is_none_or(|repo| *repo == record.repo)
        };
        let records: Vec<&WorkRecord> = records.iter().filter(is_in).collect();
        let mut groups: BTreeMap<&Ran, Vec<&WorkRecord>> = BTreeMap::new();
        for record in &records {
            groups.entry(&record.ran).or_default().push(record);
        }
        let period = filter.period.as_ref();
        // Only all of them together tell which merge a try belongs to.
        let tries = Tries::of(&records);
        let by_agent = groups.into_iter().filter_map(|(ran, records)| {
            let figures = Figures::of(&records, &tries, Some(ran), period);
            (figures != Figures::default()).then(|| (ran.clone(), figures))
        });
        Self {
            all: Figures::of(&records, &tries, None, period),
            by_agent: by_agent.collect(),
        }
    }
}
