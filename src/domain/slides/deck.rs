//! The slides, and what the last one sums up.

use serde::{Deserialize, Serialize};

use super::{Candidate, Material, PrLine, State};
use crate::domain::report::one_line;
use crate::domain::report::{StoryLine, Unread};

/// How many criteria fit on a slide. The notes have all of them.
const MOST_DETAILS: usize = 5;

/// Slides that can be saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deck {
    pub title: String,
    pub goal: Option<String>,
    pub slides: Vec<Slide>,
    /// Finished too, but without a slide.
    pub also: Vec<StoryLine>,
    /// Not finished.
    pub next: Vec<StoryLine>,
    /// Nobody knows whether these are finished.
    pub unknown: Vec<StoryLine>,
    /// These had a slide, but aren't surely done any more.
    pub dropped: Vec<StoryLine>,
    pub unread: Vec<Unread>,
}

/// One story. The user can change all texts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slide {
    pub story: StoryLine,
    /// What is better now. Its first line is the title of the slide.
    pub better: String,
    pub for_whom: String,
    pub details: Vec<String>,
    /// The path of a file that the user chose.
    pub picture: Option<String>,
    /// What to show live, one thing on each line. Only the speaker sees it.
    pub show: String,
    pub prs: Vec<PrLine>,
    pub by_agent: bool,
}

impl Slide {
    /// What is known without anybody writing: the title and the criteria.
    pub fn of(candidate: &Candidate) -> Self {
        let title = candidate.story.title.as_deref().map(one_line);
        let title = title.filter(|title| !title.is_empty());
        let title = title.unwrap_or_else(|| one_line(&candidate.story.key.0));
        let criteria = candidate.criteria.iter().map(|text| one_line(text));
        let criteria: Vec<String> = criteria.filter(|text| !text.is_empty()).collect();
        let show = if criteria.is_empty() {
            title.clone()
        } else {
            criteria.join("\n")
        };
        Self {
            story: candidate.story.clone(),
            better: title,
            for_whom: String::new(),
            details: criteria.into_iter().take(MOST_DETAILS).collect(),
            picture: None,
            show,
            prs: candidate.prs.clone(),
            by_agent: candidate.by_agent,
        }
    }
}

/// The slides that the user has chosen, in their order. The material can be newer: a story
/// that isn't surely done now gets no slide.
pub fn deck(material: &Material, chosen: Vec<Slide>) -> Deck {
    let mut slides: Vec<Slide> = Vec::new();
    let mut dropped: Vec<StoryLine> = Vec::new();
    for slide in chosen {
        let is_same = |line: &StoryLine| line.key == slide.story.key;
        let mut stories = material.stories.iter();
        let now = stories.find(|candidate| is_same(&candidate.story));
        let is_twice = slides.iter().any(|slide| is_same(&slide.story));
        if now.is_none_or(|now| now.state != State::Done) {
            dropped.push(slide.story);
        } else if !is_twice {
            slides.push(slide);
        }
    }
    let of = |state: State| {
        let stories = material.stories.iter();
        let stories = stories.filter(move |candidate| candidate.state == state);
        stories.map(|candidate| candidate.story.clone())
    };
    let has_slide = |line: &StoryLine| slides.iter().any(|slide| slide.story.key == line.key);
    Deck {
        title: material.title.clone(),
        goal: material.goal.clone(),
        also: of(State::Done).filter(|line| !has_slide(line)).collect(),
        next: of(State::Open).collect(),
        unknown: of(State::Unknown).collect(),
        unread: material.unread.clone(),
        slides,
        dropped,
    }
}
