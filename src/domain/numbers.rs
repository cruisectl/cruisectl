//! How well agents get on with stories by themselves.
//!
//! All figures come from one small [`WorkRecord`] for each work, which has no text of a
//! story or of an agent. What nobody knows is never counted as zero: it is left out of a
//! middle, and a sum with it is "at least".

use std::collections::BTreeMap;
use std::ops::Range;

use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

mod figures;
mod stop;
#[cfg(test)]
mod tests;

pub use figures::{Figures, Middle, Reason, Share, Total};
pub use stop::StopKind;

use super::StoryKey;
use super::work::{Spent, WorkId};

/// What is kept of a work once the work itself is forgotten.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkRecord {
    pub work: WorkId,
    pub story: StoryKey,
    pub repo: String,
    #[serde(default)]
    pub ran: Ran,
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
    /// How many fixes by an agent there were after a push.
    #[serde(default)]
    pub rounds: Option<u32>,
    #[serde(default)]
    pub spent: Option<Spent>,
    #[serde(default)]
    pub corrected: Corrected,
}

/// Who has built it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Ran {
    /// The program, as it is called in a terminal.
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub model: Model,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Model {
    Named(String),
    /// The settings name none, so the program has chosen it.
    ByProgram,
    /// It was changed on the way, so the work tells nothing about any of them.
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
    Dropped,
}

/// One time that a work did nothing until the user acted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    /// A newer version can have saved one that this one doesn't know.
    #[serde(deserialize_with = "known_or_other")]
    pub kind: StopKind,
    pub at: Timestamp,
}

fn known_or_other<'de, D: Deserializer<'de>>(from: D) -> Result<StopKind, D::Error> {
    let saved = Value::deserialize(from)?;
    Ok(serde_json::from_value(saved).unwrap_or(StopKind::Other))
}

/// What people still did to a pull request after cruisectl had called it clean.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corrected {
    /// Nobody could read all of it.
    #[default]
    Unknown,
    /// cruisectl has never called it clean.
    NeverClean,
    Known {
        commits: u32,
        conversations: u32,
    },
}

/// Which works count.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// `None` for all repos.
    pub repo: Option<String>,
    /// `None` for all the time.
    pub period: Option<Range<Timestamp>>,
}

/// The figures of all works that count, and of each program and model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Numbers {
    pub all: Figures,
    /// By name. Which one is better is for the user to say.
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
        let by_agent = groups.into_iter().filter_map(|(ran, records)| {
            let figures = Figures::of(&records, period);
            (figures != Figures::default()).then(|| (ran.clone(), figures))
        });
        Self {
            all: Figures::of(&records, period),
            by_agent: by_agent.collect(),
        }
    }
}
