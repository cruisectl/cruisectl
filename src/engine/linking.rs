//! Which story a pull request belongs to.

use std::collections::{HashMap, HashSet};

use super::board::find;
use super::deeds::unchanged;
use super::disk::Disk;
use super::state::State;
use super::trouble::Source;
use crate::domain::report::PrNames;
use crate::domain::work::WorkView;
use crate::domain::{
    Deed, Link, Mention, MentionPlace, Pr, PrId, PrIssues, StoryKey, StoryService,
    issues_in_branch, mentions,
};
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
        return Err(format!(
            "{pr} isn't among the pull requests any more. Look at it on GitHub."
        ));
    }
    let unknown = story.filter(|key| find(&state.shown_stories(), key).is_none());
    unknown.map_or(Ok(()), |key| {
        Err(format!(
            "{key} isn't on your board. Check the key, or sync and try again."
        ))
    })
}

/// The stories that there are, to find them by what a pull request names.
#[derive(Default)]
pub struct LinkStories {
    /// From where they are.
    service: StoryService,
    keys: HashSet<StoryKey>,
    /// Those that are issues on GitHub, by their keys in small letters. A repo can be written
    /// in another way than GitHub does.
    issues: HashMap<String, StoryKey>,
}

impl LinkStories {
    pub fn of(service: StoryService, keys: impl IntoIterator<Item = StoryKey>) -> Self {
        let keys: HashSet<StoryKey> = keys.into_iter().collect();
        let issues = keys.iter().filter(|key| key.issue().is_some());
        let issues = issues.map(|key| (key.0.to_ascii_lowercase(), key.clone()));
        Self {
            service,
            issues: issues.collect(),
            keys,
        }
    }

    /// The story with this key, as its source writes it.
    fn find(&self, key: &StoryKey) -> Option<&StoryKey> {
        let issue = || self.issues.get(&key.0.to_ascii_lowercase());
        self.keys.get(key).or_else(issue)
    }
}

/// Why it belongs to a story, which one that is, and what else it names.
///
/// `named` is all that it names, in the order in which it counts. Only what is among the
/// `stories` counts: `UTF-8` looks like one too. `manual` is what the user said, `Some(None)`
/// if it belongs to no story.
pub fn link(
    named: &[(StoryKey, Link)],
    stories: &LinkStories,
    manual: Option<&Option<StoryKey>>,
) -> (Link, Option<StoryKey>, Vec<StoryKey>) {
    let known = || {
        let known = named.iter();
        known.filter_map(|(key, why)| Some((stories.find(key)?, *why)))
    };
    let (link, story) = match (manual, known().next()) {
        (Some(story), _) => (Link::Manual, story.clone()),
        (None, Some((first, why))) => (why, Some(first.clone())),
        (None, None) => (Link::None, None),
    };
    let mut also: Vec<StoryKey> = Vec::new();
    for (key, _) in known() {
        if story.as_ref() != Some(key) && !also.contains(key) {
            also.push(key.clone());
        }
    }
    (link, story, also)
}

/// The story that is in the name of a branch of this repo, for one without a pull request.
pub fn story_of_branch(branch: &str, repo: &str, stories: &LinkStories) -> Option<StoryKey> {
    let named = mentions(branch, "", "").into_iter().map(|named| named.key);
    let issues = issues_in_branch(branch, repo).into_iter();
    named
        .chain(issues.map(|(issue, _)| issue))
        .find_map(|key| stories.find(&key).cloned())
}

fn reason(place: MentionPlace) -> Link {
    match place {
        MentionPlace::Branch => Link::Branch,
        MentionPlace::Title => Link::Title,
        MentionPlace::Body => Link::Guess,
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

    /// A story of the other service can't be on this board, so what the user said there doesn't
    /// count here. It stays saved, for the way back.
    fn said_with(&self, pr: &PrId, service: StoryService) -> Option<&Option<StoryKey>> {
        let is_here = |key: &StoryKey| key.service() == service;
        let said = self.said.get(pr)?;
        said.as_ref().is_none_or(is_here).then_some(said)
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

    #[cfg(test)]
    pub fn linked(&self, pr: Pr, stories: &LinkStories) -> Pr {
        self.linked_with(pr, stories, None)
    }

    /// The pull request with its story. As it comes from GitHub, `also` has the
    /// keys of all its texts. `own` is the story of the work that it comes from.
    pub fn linked_with(&self, pr: Pr, stories: &LinkStories, own: Option<&StoryKey>) -> Pr {
        let named = named(&pr.branch, &pr.title, &pr.also);
        let (link, story, also) = self.decide(&pr.id, named, &pr.issues, stories, own);
        Pr {
            story,
            link,
            also,
            issues: PrIssues::default(),
            ..pr
        }
    }

    /// The same for one that the board of pull requests may not have.
    pub fn story_of(&self, pr: &ActivePr, stories: &LinkStories) -> (Link, Option<StoryKey>) {
        let named = named(&pr.branch, &pr.title, &pr.names);
        let (link, story, _) = self.decide(&pr.id, named, &pr.issues, stories, None);
        (link, story)
    }

    /// All that it names, whether there is such a story or not. `story` is its own, if that is
    /// known, also from what the user said. `service` has the stories.
    pub fn names_of(
        &self,
        pr: &ActivePr,
        story: Option<&StoryKey>,
        service: StoryService,
    ) -> PrNames {
        let are_stories = service == StoryService::GitHub;
        let mut sure: Vec<StoryKey> = Vec::new();
        let issues = pr.issues.named.iter();
        let of_sure = issues.filter(|(_, link)| are_stories && link.is_sure());
        for key in of_sure.map(|(key, _)| key).chain(story) {
            if !sure.contains(key) {
                sure.push(key.clone());
            }
        }
        let texts = named(&pr.branch, &pr.title, &pr.names).into_iter();
        let mut all: Vec<StoryKey> = texts.map(|named| named.key).collect();
        all.extend(pr.issues.named.iter().map(|(key, _)| key.clone()));
        // Also a story of the other service, from the time in which it had the stories.
        all.extend(self.said.get(&pr.id).cloned().flatten());
        all.extend(sure.iter().cloned());
        let mut keys: Vec<StoryKey> = Vec::new();
        for key in all {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        PrNames {
            pr: pr.id.clone(),
            commits: pr.commits.clone(),
            keys,
            sure,
            is_whole: !are_stories || pr.issues.knows_closed,
        }
    }

    fn decide(
        &self,
        pr: &PrId,
        named: Vec<Mention>,
        issues: &PrIssues,
        stories: &LinkStories,
        own: Option<&StoryKey>,
    ) -> (Link, Option<StoryKey>, Vec<StoryKey>) {
        let named = named.into_iter().map(|x| (x.key, reason(x.place)));
        let mut named: Vec<_> = named.chain(issues.named.iter().cloned()).collect();
        if let Some(own) = own.and_then(|own| stories.find(own)) {
            // What everybody can read there is the better reason, if it leaves no doubt.
            let mut found = named.iter();
            let first = found.find_map(|(key, why)| Some((stories.find(key)?, why)));
            if first.is_none_or(|(first, why)| first != own || !why.is_sure()) {
                named.insert(0, (own.clone(), Link::Own));
            }
        }
        let (link, story, also) = link(&named, stories, self.said_with(pr, stories.service));
        let is_unread = link == Link::None && !stories.issues.is_empty() && !issues.knows_closed;
        (if is_unread { Link::Unread } else { link }, story, also)
    }
}

/// `all` are the keys of all texts.
fn named(branch: &str, title: &str, all: &[StoryKey]) -> Vec<Mention> {
    // The branch of a fork comes with its owner, whose name can look like a key.
    let branch = branch.rsplit(':').next().unwrap_or_default();
    let mut named = mentions(branch, title, "");
    for key in all {
        if !named.iter().any(|known| known.key == *key) {
            let (key, place) = (key.clone(), MentionPlace::Body);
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

impl State {
    /// The story of the work that this pull request comes from. One of another site can have
    /// the same key.
    pub fn own_story(&self, id: &PrId) -> Option<&StoryKey> {
        let mut works = self.works.iter().flatten();
        let is_its = |work: &&WorkView| work.pr.as_ref() == Some(id);
        let is_here = |work: &WorkView| match (&work.account, &self.whose.account) {
            (Some(its), Some(now)) => its.has_same_site(now),
            (its, now) => its.is_none() && now.is_none(),
        };
        let work = works.find(|work| is_its(work) && is_here(work))?;
        Some(&work.story)
    }

    /// `None` if we know no such open pull request.
    pub fn named_by_pr(&self, id: &PrId) -> Option<NamedByPr> {
        let mut prs = self.github.shown_prs().into_iter();
        let pr = prs.find(|pr| pr.id == *id && pr.is_open())?;
        Some(self.named_by(pr))
    }

    /// The keys that this one names, if GitHub's list has it. It can be merged.
    pub fn keys_in_pr(&self, id: &PrId) -> Option<Vec<StoryKey>> {
        let mut prs = self.github.shown_prs().into_iter();
        let pr = prs.find(|pr| pr.id == *id)?;
        Some(self.named_by(pr).keys)
    }

    fn named_by(&self, pr: Pr) -> NamedByPr {
        let id = &pr.id;
        let said = self.links.said_with(id, self.service());
        let mut keys = Vec::new();
        let texts = named(&pr.branch, &pr.title, &pr.also).into_iter();
        let issues = pr.issues.named.iter().map(|(key, _)| key.clone());
        let own = self.own_story(id).cloned();
        let texts = texts.map(|mention| mention.key).chain(issues);
        for key in texts.chain(own) {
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
        // The board can write the repo of an issue in another way.
        if let StoryOfPr::Known(story) = &story
            && !keys.contains(story)
        {
            keys.push(story.clone());
        }
        NamedByPr { story, keys }
    }

    fn story_among(&self, pr: Pr, keys: &[StoryKey]) -> StoryOfPr {
        let stories = self.shown_stories();
        let on_board = stories.iter().map(|story| story.key.clone());
        let on_board = LinkStories::of(self.service(), on_board);
        let own = self.own_story(&pr.id);
        let on_board = self.links.linked_with(pr.clone(), &on_board, own);
        if let Some(key) = on_board.story {
            return StoryOfPr::Known(key);
        }
        let is_like_one = |key: &&StoryKey| {
            let of_key = key.project().unwrap_or_default();
            let mut projects = stories.iter().filter_map(|story| story.key.project());
            // The number of an issue can also be a pull request, or mean something else.
            let mut issues = pr.issues.named.iter();
            let is_guess = key.issue().is_some()
                && !issues.any(|(issue, link)| issue == *key && link.is_sure());
            !is_guess && projects.any(|project| project.eq_ignore_ascii_case(of_key))
        };
        let likely = keys.iter().filter(is_like_one).cloned();
        let likely = LinkStories::of(self.service(), likely);
        match self.links.linked_with(pr, &likely, own).story {
            Some(key) => StoryOfPr::Elsewhere(key),
            None if keys.is_empty() => StoryOfPr::None,
            None => StoryOfPr::Unsure,
        }
    }
}

#[cfg(test)]
#[path = "linking_tests.rs"]
mod tests;
