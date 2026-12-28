//! What agents noticed, as the user sees it and puts it away.

use std::cmp::Reverse;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Noticed, NoticedGap, Origin, groups};
use crate::domain::StoryKey;

/// The newest ones. Of more, [`groups`] would take too long, and nobody reads them all.
pub const MOST_SHOWN: usize = 300;

/// Which one it is: the step in which an agent noticed it, and its place in the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NoticedId {
    pub step: Uuid,
    pub nth: usize,
}

impl Noticed {
    pub fn id(&self) -> NoticedId {
        NoticedId {
            step: self.from.step,
            nth: self.nth,
        }
    }
}

/// All that the user has not put away.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticedPage {
    /// As [`groups`] puts them together. None of them is empty.
    pub groups: Vec<Vec<Noticed>>,
    /// The newest one first.
    pub gaps: Vec<NoticedStoryGap>,
    /// How many are too old to be here.
    pub older: usize,
    /// What could not be read, for the user.
    pub problems: Vec<String>,
}

/// What is missing of the agents that worked on one story.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticedStoryGap {
    pub site: Option<String>,
    pub repo: String,
    pub story: StoryKey,
    /// The steps that have told more than what is kept.
    pub steps: Vec<Uuid>,
    /// How many are missing for sure.
    pub left_out: usize,
    /// Whether nobody could read what one of the steps told, so that there can be more.
    pub may_be_more: bool,
    /// The newest one.
    pub at: Timestamp,
}

/// What the user doesn't want to see any more. It names what was on their screen, since others
/// can have come since.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoticedPutAway {
    pub noticed: Vec<NoticedId>,
    /// The steps of these gaps.
    pub gaps: Vec<Uuid>,
}

impl NoticedPage {
    /// This can take seconds, as [`groups`] does.
    pub fn new(mut noticed: Vec<Noticed>, gaps: &[NoticedGap], problems: Vec<String>) -> Self {
        noticed.sort_by_key(|it| (it.from.at, it.from.step, it.nth));
        let older = noticed.len().saturating_sub(MOST_SHOWN);
        let groups = groups(&noticed[older..]).into_iter();
        Self {
            groups: groups
                .map(|group| group.into_iter().cloned().collect())
                .collect(),
            gaps: by_story(gaps),
            older,
            problems,
        }
    }
}

fn by_story(gaps: &[NoticedGap]) -> Vec<NoticedStoryGap> {
    let mut all: Vec<NoticedStoryGap> = Vec::new();
    for NoticedGap { from, left_out } in gaps {
        let is_its = |gap: &NoticedStoryGap| {
            (&gap.site, &gap.repo, &gap.story) == (&from.site, &from.repo, &from.story)
        };
        let index = all.iter().position(is_its).unwrap_or_else(|| {
            all.push(NoticedStoryGap::empty(from));
            all.len() - 1
        });
        let gap = &mut all[index];
        gap.steps.push(from.step);
        gap.left_out += left_out.unwrap_or(0);
        gap.may_be_more |= left_out.is_none();
        gap.at = gap.at.max(from.at);
    }
    all.sort_by_key(|gap| Reverse(gap.at));
    all
}

impl NoticedStoryGap {
    fn empty(from: &Origin) -> Self {
        Self {
            site: from.site.clone(),
            repo: from.repo.clone(),
            story: from.story.clone(),
            steps: Vec::new(),
            left_out: 0,
            may_be_more: false,
            at: from.at,
        }
    }
}
