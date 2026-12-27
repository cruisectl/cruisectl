//! Which story a pull request belongs to.

use std::collections::{HashMap, HashSet};

use super::board::find;
use super::deeds::unchanged;
use super::disk::Disk;
use super::state::State;
use super::trouble::Source;
use crate::domain::{Deed, Link, Pr, PrId, StoryKey};
use crate::github::{Mention, Place, mentions};
use crate::ports::ActivePr;
use crate::store::{PrLink, Store};

/// Keeps what the user said about the story of a pull request, for
/// [`Deed::Link`] and [`Deed::ForgetLink`]. Returns the disk that saves it now.
pub fn keep_link(state: &mut State, deed: &Deed) -> Result<Disk, String> {
    let (pr, link) = match deed {
        Deed::Link { pr, story } => {
            may_link(state, pr, story.as_ref()).map_err(|why| unchanged(&why))?;
            let (pr, story) = (pr.clone(), story.clone());
            (pr.clone(), Some(PrLink { pr, story }))
        }
        Deed::ForgetLink { pr } => (pr.clone(), None),
        _ => return Err(unchanged("This is about no story.")),
    };
    let all = state.links.say(pr, link);
    let save = move |store: &mut Store| {
        all.iter().try_for_each(|(pr, link)| match link {
            Some(link) => store.save_link(link),
            None => store.forget_link(pr),
        })
    };
    state.store.save(Source::SavedLinks, "your link", save);
    Ok(state.store.clone())
}

fn may_link(state: &State, pr: &PrId, story: Option<&StoryKey>) -> Result<(), String> {
    if !state.github.data.prs.iter().any(|known| known.id == *pr) {
        return Err(format!("{pr} isn't among the pull requests any more."));
    }
    let unknown = story.filter(|key| find(&state.shown_stories(), key).is_none());
    unknown.map_or(Ok(()), |key| {
        Err(format!(
            "{key} isn't on your board. Check the key, or sync and try again."
        ))
    })
}

/// Why it belongs to a story, which one that is, and what else it names.
///
/// `stories` are those that Jira has: `UTF-8` looks like a story too. `manual` is
/// what the user said, `Some(None)` if it belongs to no story.
pub fn link(
    mentions: &[Mention],
    stories: &HashSet<StoryKey>,
    manual: Option<&Option<StoryKey>>,
) -> (Link, Option<StoryKey>, Vec<StoryKey>) {
    // They come in the order of what they are worth.
    let known = || mentions.iter().filter(|x| stories.contains(&x.key));
    let (link, story) = match (manual, known().next()) {
        (Some(story), _) => (Link::Manual, story.clone()),
        (None, Some(first)) => (reason(first.place), Some(first.key.clone())),
        (None, None) => (Link::None, None),
    };
    let mut also: Vec<StoryKey> = Vec::new();
    for Mention { key, .. } in known() {
        if story.as_ref() != Some(key) && !also.contains(key) {
            also.push(key.clone());
        }
    }
    (link, story, also)
}

fn reason(place: Place) -> Link {
    match place {
        Place::Branch => Link::Branch,
        Place::Title => Link::Title,
        Place::Body => Link::Guess,
    }
}

/// What the user said about pull requests.
#[derive(Default)]
pub struct Links {
    said: HashMap<PrId, Option<StoryKey>>,
    /// What the disk may lack, `None` for those that have to go.
    unsaved: Vec<(PrId, Option<PrLink>)>,
}

impl Links {
    pub fn load(&mut self, links: impl IntoIterator<Item = PrLink>) {
        let links = links.into_iter().map(|link| (link.pr, link.story));
        self.said.extend(links);
    }

    /// `None` if the branch and the title decide again. Returns all that has to be
    /// saved now, since a new save replaces one that still waits.
    fn say(&mut self, pr: PrId, link: Option<PrLink>) -> Vec<(PrId, Option<PrLink>)> {
        self.unsaved.retain(|(known, _)| *known != pr);
        match &link {
            Some(link) => self.load([link.clone()]),
            None => {
                self.said.remove(&pr);
            }
        }
        self.unsaved.push((pr, link));
        self.unsaved.clone()
    }

    pub fn are_saved(&mut self) {
        self.unsaved.clear();
    }

    /// The pull request with its story. As it comes from GitHub, `also` has the
    /// keys of all its texts.
    pub fn linked(&self, pr: Pr, stories: &HashSet<StoryKey>) -> Pr {
        let named = named(&pr.branch, &pr.title, &pr.also);
        let (link, story, also) = link(&named, stories, self.said.get(&pr.id));
        Pr {
            story,
            link,
            also,
            ..pr
        }
    }

    /// The same for one that the board of pull requests may not have.
    pub fn story_of(&self, pr: &ActivePr, stories: &HashSet<StoryKey>) -> (Link, Option<StoryKey>) {
        let named = named(&pr.branch, &pr.title, &pr.names);
        let (link, story, _) = link(&named, stories, self.said.get(&pr.id));
        (link, story)
    }
}

/// `all` are the keys of all texts.
fn named(branch: &str, title: &str, all: &[StoryKey]) -> Vec<Mention> {
    // The branch of a fork comes with its owner, whose name can look like a key.
    let branch = branch.rsplit(':').next().unwrap_or_default();
    let mut named = mentions(branch, title, "");
    for key in all {
        if !named.iter().any(|known| known.key == *key) {
            let (key, place) = (key.clone(), Place::Body);
            named.push(Mention { key, place });
        }
    }
    named
}

/// The story of a pull request, for somebody who has to know it for sure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoryOfPr {
    /// The user said so, or it names nothing.
    None,
    Known(StoryKey),
    /// The board doesn't have it, but one of its projects has such keys.
    Elsewhere(StoryKey),
    /// The board has no story of the projects of all names, so each can be a story or not.
    Unsure,
    /// Jira hasn't said yet what is on the board.
    Unread,
}

/// What a pull request says about its story.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedByPr {
    pub story: StoryOfPr,
    /// All that looks like the key of a story, also `UTF-8`, and the story itself. Empty if
    /// the user said that it belongs to none.
    pub keys: Vec<StoryKey>,
}

/// What a pull request says about its story.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedByPr {
    pub story: StoryOfPr,
    /// All that looks like the key of a story, also `UTF-8`, and the story itself. Empty if
    /// the user said that it belongs to none.
    pub keys: Vec<StoryKey>,
}

impl StoryOfPr {
    pub fn key(self) -> Option<StoryKey> {
        match self {
            Self::None => None,
            Self::Known(key) | Self::Elsewhere(key) => Some(key),
        }
    }
}

impl State {
    /// `None` if we know no such open pull request.
    pub fn named_by_pr(&self, id: &PrId) -> Option<NamedByPr> {
        let mut prs = self.github.shown_prs().into_iter();
        let pr = prs.find(|pr| pr.id == *id && pr.is_open())?;
        let said = self.links.said.get(id);
        let mut keys = Vec::new();
        for Mention { key, .. } in named(&pr.branch, &pr.title, &pr.also) {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        match said {
            Some(None) => keys.clear(),
            Some(Some(story)) if !keys.contains(story) => keys.push(story.clone()),
            _ => {}
        }
        let is_undecided = said.is_none() && !keys.is_empty();
        let story = if is_undecided && self.synced_at().is_none() {
            StoryOfPr::Unread
        } else {
            self.story_among(pr, &keys)
        };
        Some(NamedByPr { story, keys })
    }

    fn story_among(&self, pr: Pr, keys: &[StoryKey]) -> StoryOfPr {
        let stories = self.shown_stories();
        let on_board = stories.iter().map(|story| story.key.clone()).collect();
        if let Some(key) = self.links.linked(pr.clone(), &on_board).story {
            return StoryOfPr::Known(key);
        }
        let is_like_one = |key: &&StoryKey| {
            let project = key.project();
            stories.iter().any(|story| story.key.project() == project)
        };
        let likely = keys.iter().filter(is_like_one).cloned().collect();
        match self.links.linked(pr, &likely).story {
            Some(key) => StoryOfPr::Elsewhere(key),
            None if keys.is_empty() => StoryOfPr::None,
            None => StoryOfPr::Unsure,
        }
    }
}

#[cfg(test)]
#[path = "linking_tests.rs"]
mod tests;
