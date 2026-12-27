//! Which finished stories are worth a slide.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::fillers::is_filler;
use super::{DemoMaterial, DemoStory, StoryState};
use crate::domain::StoryKey;
use crate::domain::likeness::{is_same_topic, topics};

/// Nobody listens to more.
const MOST: usize = 5;
/// With fewer, stories without a reason of their own are taken too.
const LEAST: usize = 3;
/// One shared word is in many stories.
const SHARED_WORDS: usize = 2;
/// How Jira calls what is there for users, in small letters.
const FOR_USERS: [&str; 4] = ["story", "user story", "feature", "new feature"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub key: StoryKey,
    pub reason: SlideReason,
}

/// Why a story is worth a slide. If several are true, the first one here is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SlideReason {
    ServesGoal,
    UsersNotice,
    Large,
    LittleElse,
}

impl SlideReason {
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
pub fn suggest(material: &DemoMaterial) -> Suggestion {
    let goal = SprintGoal::of(material);
    let is_done = |candidate: &&DemoStory| candidate.state == StoryState::Done;
    let done: Vec<&DemoStory> = material.stories.iter().filter(is_done).collect();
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
        .filter(|pick| pick.reason != SlideReason::LittleElse);
    let wanted = telling.count().clamp(LEAST, MOST);
    picks.truncate(wanted);
    Suggestion {
        picks,
        note: note(material, done.len()),
    }
}

fn reason(candidate: &DemoStory, goal: &SprintGoal, all: &[DemoStory]) -> SlideReason {
    let kind = candidate.kind.trim().to_lowercase();
    if goal.is_served_by(candidate) {
        SlideReason::ServesGoal
    } else if FOR_USERS.contains(&kind.as_str()) {
        SlideReason::UsersNotice
    } else if is_large(candidate, all) {
        SlideReason::Large
    } else {
        SlideReason::LittleElse
    }
}

/// Whether at most a third of the estimated stories are as large as this one.
fn is_large(candidate: &DemoStory, all: &[DemoStory]) -> bool {
    let Some(size) = size(candidate) else {
        return false;
    };
    let sizes: Vec<f32> = all.iter().filter_map(self::size).collect();
    let as_large = sizes.iter().filter(|other| **other >= size).count();
    as_large * 3 <= sizes.len()
}

fn size(candidate: &DemoStory) -> Option<f32> {
    let points = candidate.points;
    points.filter(|points| points.is_finite() && *points > 0.0)
}

struct SprintGoal {
    /// What the keys of the sprint's stories begin with, in small letters: `pay-` or
    /// `shop/pay#`.
    projects: Vec<String>,
    keys: Vec<String>,
    topics: Vec<String>,
}

impl SprintGoal {
    fn of(material: &DemoMaterial) -> Self {
        // The number of an issue can stand alone.
        let mut projects = vec!["#".to_string()];
        for candidate in &material.stories {
            let key = candidate.story.key.0.to_lowercase();
            let project = key.trim_end_matches(|c: char| c.is_ascii_digit());
            if !projects.iter().any(|known| known == project) {
                projects.push(project.into());
            }
        }
        let text = material.goal.as_deref().unwrap_or_default();
        let (keys, words) = without_keys(text, &projects);
        let mut topics: Vec<String> = Vec::new();
        for topic in telling(&words) {
            if !topics.iter().any(|known| is_same_topic(known, &topic)) {
                topics.push(topic);
            }
        }
        Self {
            projects,
            keys,
            topics,
        }
    }

    fn is_served_by(&self, candidate: &DemoStory) -> bool {
        let key = candidate.story.key.0.to_lowercase();
        let texts = [candidate.story.title.as_ref(), candidate.epic.as_ref()];
        let mut texts = texts.into_iter().flatten().chain(&candidate.criteria);
        self.keys.contains(&key) || texts.any(|text| self.fits(text))
    }

    fn fits(&self, text: &str) -> bool {
        let (_, text) = without_keys(text, &self.projects);
        let words: Vec<String> = telling(&text).collect();
        let is_in = |topic: &&String| words.iter().any(|word| is_same_topic(topic, word));
        let shared = self.topics.iter().filter(is_in).count();
        // The goal can be a single word.
        shared > 0 && shared >= self.topics.len().min(SHARED_WORDS)
    }
}

fn telling(text: &str) -> impl Iterator<Item = String> {
    let topics = topics(text).into_iter();
    topics.filter(|topic| !is_filler(topic))
}

/// The keys in a text and the text without them, both in small letters. The parts of a key,
/// such as `pay` and `12`, aren't words.
fn without_keys(text: &str, projects: &[String]) -> (Vec<String>, String) {
    let text = text.to_lowercase();
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let mut found: Vec<Range<usize>> = Vec::new();
    for project in projects {
        for (start, _) in text.match_indices(project.as_str()) {
            let rest = &text[start + project.len()..];
            let after = rest.trim_start_matches(|c: char| c.is_ascii_digit());
            let has_number = after.len() < rest.len();
            let is_whole = !text[..start].ends_with(|c| is_part(c) || c == '-');
            if has_number && is_whole && !after.starts_with(is_part) {
                found.push(start..text.len() - after.len());
            }
        }
    }
    found.sort_by_key(|key| key.start);
    let mut others = String::with_capacity(text.len());
    let mut from = 0;
    for key in &found {
        // Strange keys can lie in each other.
        others.push_str(text.get(from..key.start).unwrap_or_default());
        from = key.end;
    }
    others.push_str(&text[from..]);
    let keys = found.into_iter().map(|key| text[key].to_string());
    (keys.collect(), others)
}

fn note(material: &DemoMaterial, done: usize) -> Option<String> {
    let stories = material.stories.iter();
    let unknown = stories.filter(|candidate| candidate.state == StoryState::Unknown);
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
