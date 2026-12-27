//! When an agent tidies up a repo by itself, and about what.
//!
//! Tidying up comes last: every story goes before it, and in each repo there is only one
//! at a time. What we could not read counts against it.
//!
//! Whether its change is small enough and tidies up at all is in `change.rs`.

mod change;

#[cfg(test)]
mod tests;

use std::fmt;

use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::clean::clean;

pub use change::{AfterTidyUp, MOST_FILES, MOST_LINES, NoTidyUp, RefusedTidyUp, TidyChange, judge};

/// What to look for if the user names nothing.
const DEFAULTS: [&str; 3] = ["duplicate code", "outdated docs", "broken rules"];

/// How often an agent tidies up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TidyEvery {
    Daily,
    Weekly,
    Monthly,
}

/// What to look for, in the words of the user.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TidyTopic(String);

/// At least one, and none twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TidyTopics(Vec<TidyTopic>);

/// What the user has set for a repo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TidyUps {
    pub every: TidyEvery,
    pub topics: TidyTopics,
}

/// The newest run in a repo. One that found nothing worth a change was a run too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LastTidyUp {
    Never,
    Began { at: Timestamp, topic: TidyTopic },
    Unknown,
}

/// What became of the pull request before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarlierTidyUp {
    /// Merged or closed, or there never was one.
    Over,
    /// Open, or an agent still works on it.
    Open,
    Unknown,
}

/// What else goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AroundTidyUp {
    /// The stories in the queue, and those that wait for an agent.
    pub waiting_stories: usize,
    /// How many more agents may run.
    pub free_agents: usize,
    /// How many more pull requests may wait for the team.
    pub free_prs: usize,
    /// About this repo alone.
    pub earlier: EarlierTidyUp,
}

/// Why no agent tidies up now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TidyUpWaits {
    Off,
    /// Nobody could read when the last one was.
    LastUnknown,
    /// Its turn comes at this time.
    Until(Timestamp),
    EarlierOpen,
    /// Nobody could read whether the one before is still open.
    EarlierUnknown,
    StoryWaits,
    NoFreeAgent,
    TooManyPrs,
}

impl TidyTopic {
    /// In characters.
    pub const MOST: usize = 200;

    /// A long one is never cut, since the user would not know what is missing.
    pub fn of(text: &str) -> Result<Self, String> {
        let words: Vec<_> = clean(text).split_whitespace().map(String::from).collect();
        let text = words.join(" ");
        if text.is_empty() {
            return Err("A topic for tidying up is empty. Say what to look for.".into());
        }
        if text.chars().count() > Self::MOST {
            return Err(
                "A topic for tidying up has at most 200 characters. Make it shorter.".into(),
            );
        }
        Ok(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn is_same(&self, other: &Self) -> bool {
        self.0.to_lowercase() == other.0.to_lowercase()
    }
}

/// It is a text of the user.
impl fmt::Debug for TidyTopic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TidyTopic(***)")
    }
}

impl TidyTopics {
    pub fn of(texts: &[&str]) -> Result<Self, String> {
        let mut topics: Vec<TidyTopic> = Vec::new();
        for text in texts {
            let topic = TidyTopic::of(text)?;
            if !topics.iter().any(|other| other.is_same(&topic)) {
                topics.push(topic);
            }
        }
        if topics.is_empty() {
            return Err("Tidying up needs at least one topic.".into());
        }
        Ok(Self(topics))
    }

    pub fn all(&self) -> &[TidyTopic] {
        &self.0
    }

    /// The one after `last`. If the user took that one out, it starts again with the first.
    fn after(&self, last: Option<&TidyTopic>) -> &TidyTopic {
        let is_last = |topic: &TidyTopic| last.is_some_and(|last| last.is_same(topic));
        let next = self.0.iter().position(is_last).map_or(0, |at| at + 1);
        &self.0[next % self.0.len()]
    }
}

impl Default for TidyTopics {
    fn default() -> Self {
        Self(DEFAULTS.map(|topic| TidyTopic(topic.into())).into())
    }
}

impl TidyEvery {
    /// In hours, so that no time zone matters. A month is 30 days.
    const fn length(self) -> SignedDuration {
        let days = match self {
            Self::Daily => 1,
            Self::Weekly => 7,
            Self::Monthly => 30,
        };
        SignedDuration::from_hours(24 * days)
    }
}

/// What to look for now, or why nothing starts. `None` as settings means off.
///
/// Nothing makes up for missed runs: the next one counts from when the last one really
/// began. So a daily run can begin a little later each day.
pub fn due<'a>(
    settings: Option<&'a TidyUps>,
    last: &LastTidyUp,
    around: &AroundTidyUp,
    now: Timestamp,
) -> Result<&'a TidyTopic, TidyUpWaits> {
    let settings = settings.ok_or(TidyUpWaits::Off)?;
    let last = match last {
        LastTidyUp::Never => None,
        LastTidyUp::Began { at, topic } => {
            let length = settings.every.length();
            // If the clock was years ahead once, it must not stop all runs until then.
            if now.duration_since(*at).abs() < length {
                return Err(TidyUpWaits::Until(
                    at.checked_add(length).unwrap_or(Timestamp::MAX),
                ));
            }
            Some(topic)
        }
        LastTidyUp::Unknown => return Err(TidyUpWaits::LastUnknown),
    };
    match around.earlier {
        EarlierTidyUp::Over => {}
        EarlierTidyUp::Open => return Err(TidyUpWaits::EarlierOpen),
        EarlierTidyUp::Unknown => return Err(TidyUpWaits::EarlierUnknown),
    }
    if around.waiting_stories > 0 {
        return Err(TidyUpWaits::StoryWaits);
    }
    if around.free_agents == 0 {
        return Err(TidyUpWaits::NoFreeAgent);
    }
    if around.free_prs == 0 {
        return Err(TidyUpWaits::TooManyPrs);
    }
    Ok(settings.topics.after(last))
}

impl AroundTidyUp {
    /// Whether one that has begun may start its next step. A story that came later goes
    /// first.
    pub fn lets_go_on(&self) -> bool {
        self.waiting_stories == 0
    }
}
