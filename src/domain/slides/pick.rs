//! Which finished stories are worth a slide.

use serde::{Deserialize, Serialize};

use super::{Candidate, Material, State};
use crate::domain::StoryKey;
use crate::domain::likeness::{is_same_topic, topics};

/// Nobody listens to more.
const MOST: usize = 5;
/// With fewer, stories without a reason of their own are taken too.
const LEAST: usize = 3;
/// One shared word is in many stories.
const SHARED_WORDS: usize = 2;
/// Words in small letters that are in the goal of any sprint, in English and German.
const COMMON: [&str; 46] = [
    "able", "can", "could", "do", "done", "finish", "first", "get", "goal", "have", "it", "its",
    "make", "more", "must", "new", "no", "not", "should", "so", "sprint", "story", "stories",
    "that", "this", "user", "users", "want", "we", "will", "work", "you", "your", "benutzer",
    "ist", "kann", "können", "neu", "neue", "nicht", "nutzer", "sie", "sind", "soll", "wir",
    "ziel",
];
/// How Jira calls what is there for users, in small letters.
const FOR_USERS: [&str; 4] = ["story", "user story", "feature", "new feature"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub key: StoryKey,
    pub reason: Reason,
}

/// Why a story is worth a slide. If several are true, the first one here is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Reason {
    ServesGoal,
    UsersNotice,
    Large,
    LittleElse,
}

impl Reason {
    pub fn text(self) -> &'static str {
        match self {
            Self::ServesGoal => "Fits the goal of the sprint",
            Self::UsersNotice => "A story that users may notice",
            Self::Large => "One of the largest",
            Self::LittleElse => "Little else stands out",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    /// The best first.
    pub picks: Vec<Pick>,
    /// Why there are so few, or what isn't known. Whole sentences.
    pub note: Option<String>,
}

/// Three to five finished stories, or all if there are fewer.
pub fn suggest(material: &Material) -> Suggestion {
    let goal = Goal::of(material.goal.as_deref().unwrap_or_default());
    let is_done = |candidate: &&Candidate| candidate.state == State::Done;
    let done: Vec<&Candidate> = material.stories.iter().filter(is_done).collect();
    let mut picks: Vec<Pick> = done
        .iter()
        .map(|candidate| Pick {
            key: candidate.story.key.clone(),
            reason: reason(candidate, &goal, &material.stories),
        })
        .collect();
    // Stories with the same reason stay in the order of their rank.
    picks.sort_by_key(|pick| pick.reason);
    let telling = picks
        .iter()
        .filter(|pick| pick.reason != Reason::LittleElse);
    let wanted = telling.count().clamp(LEAST, MOST);
    picks.truncate(wanted);
    Suggestion {
        picks,
        note: note(material, done.len()),
    }
}

fn reason(candidate: &Candidate, goal: &Goal, all: &[Candidate]) -> Reason {
    let kind = candidate.kind.trim().to_lowercase();
    if goal.is_served_by(candidate) {
        Reason::ServesGoal
    } else if FOR_USERS.contains(&kind.as_str()) {
        Reason::UsersNotice
    } else if is_large(candidate, all) {
        Reason::Large
    } else {
        Reason::LittleElse
    }
}

/// Whether at most a third of the estimated stories are as large as this one.
fn is_large(candidate: &Candidate, all: &[Candidate]) -> bool {
    let Some(size) = size(candidate) else {
        return false;
    };
    let sizes: Vec<f32> = all.iter().filter_map(self::size).collect();
    let as_large = sizes.iter().filter(|other| **other >= size).count();
    as_large * 3 <= sizes.len()
}

fn size(candidate: &Candidate) -> Option<f32> {
    let points = candidate.points;
    points.filter(|points| points.is_finite() && *points > 0.0)
}

struct Goal {
    /// In capitals, as keys are.
    names: Vec<String>,
    topics: Vec<String>,
}

impl Goal {
    fn of(text: &str) -> Self {
        let is_name = |c: char| c.is_alphanumeric() || "-_".contains(c);
        let names = text.split(|c| !is_name(c)).map(str::to_uppercase);
        let mut own: Vec<String> = Vec::new();
        for topic in telling(text) {
            if !own.iter().any(|known| is_same_topic(known, &topic)) {
                own.push(topic);
            }
        }
        Self {
            names: names.collect(),
            topics: own,
        }
    }

    fn is_served_by(&self, candidate: &Candidate) -> bool {
        let key = candidate.story.key.0.to_uppercase();
        let texts = [candidate.story.title.as_ref(), candidate.epic.as_ref()];
        let mut texts = texts.into_iter().flatten().chain(&candidate.criteria);
        self.names.contains(&key) || texts.any(|text| self.fits(text))
    }

    fn fits(&self, text: &str) -> bool {
        let words: Vec<String> = telling(text).collect();
        let is_in = |topic: &&String| words.iter().any(|word| is_same_topic(topic, word));
        let shared = self.topics.iter().filter(is_in).count();
        // The goal can be a single word.
        shared > 0 && shared >= self.topics.len().min(SHARED_WORDS)
    }
}

fn telling(text: &str) -> impl Iterator<Item = String> {
    let topics = topics(text).into_iter();
    topics.filter(|topic| !COMMON.contains(&topic.as_str()))
}

fn note(material: &Material, done: usize) -> Option<String> {
    let stories = material.stories.iter();
    let unknown = stories.filter(|candidate| candidate.state == State::Unknown);
    let unknown = unknown.count();
    let is_cut = material.lacks_stories();
    let is_sure = unknown == 0 && !is_cut;
    let found = match (done, is_sure) {
        (0, true) => Some("No story is finished yet.".into()),
        (0, false) => Some("No finished story was found.".into()),
        (1, true) => Some("Only 1 story is finished.".into()),
        (1, false) => Some("Only 1 finished story was found.".into()),
        (LEAST.., _) => None,
        (done, true) => Some(format!("Only {done} stories are finished.")),
        (done, false) => Some(format!("Only {done} finished stories were found.")),
    };
    let unknown = match unknown {
        0 => None,
        1 => Some("Whether 1 more is finished isn't known.".into()),
        more => Some(format!("Whether {more} more are finished isn't known.")),
    };
    let cut = is_cut.then(|| "Not all stories could be read.".to_string());
    let sentences: Vec<String> = [found, unknown, cut].into_iter().flatten().collect();
    (!sentences.is_empty()).then(|| sentences.join(" "))
}
