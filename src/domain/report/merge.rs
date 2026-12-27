//! Puts the facts of all sources together, with everything once.

use std::collections::BTreeMap;

use jiff::SignedDuration;

use super::{Day, Done, Facts, Item, Period, Place, Report, Source, StoryLine, Who};
use crate::domain::{PrId, StoryKey, Verdict};

/// How far our clock and that of a service can be apart for the same thing, with the way
/// to the service in between.
const NEAR: SignedDuration = SignedDuration::from_mins(2);

impl Report {
    /// The stories keep the order in which the sources name them.
    pub fn new(period: Period, sources: Vec<Facts>) -> Self {
        let mut all = Facts::default();
        for source in sources {
            all.stories.extend(source.stories);
            all.items.extend(source.items);
            all.hours.extend(source.hours);
            all.agent_time.extend(source.agent_time);
            for unread in source.unread {
                if !all.unread.contains(&unread) {
                    all.unread.push(unread);
                }
            }
        }
        all.stories = known_once(all.stories);
        all.items = done_once(all.items);
        // Only now, since the service can say that something of the log was a moment later.
        let is_in = |item: &Item| item.at.is_none_or(|at| period.contains(at));
        all.items.retain(is_in);
        // What has only a date is left to the pages, which know the time zone.
        all.hours.retain(|hours| match hours.day {
            Day::At(at) => period.contains(at),
            Day::On(_) => true,
        });
        all.agent_time.retain(|time| period.contains(time.at));
        Self { period, facts: all }
    }
}

fn known_once(all: Vec<StoryLine>) -> Vec<StoryLine> {
    let mut places = BTreeMap::new();
    let mut once: Vec<StoryLine> = Vec::new();
    for story in all {
        let place = *places.entry(story.key.clone()).or_insert(once.len());
        match once.get_mut(place) {
            Some(known) => {
                known.title = known.title.take().or(story.title);
                known.link = known.link.take().or(story.link);
            }
            None => once.push(story),
        }
    }
    once
}

/// In the order in which it was done, with what has no time at the end.
fn done_once(all: Vec<Item>) -> Vec<Item> {
    let mut same: BTreeMap<Event, Vec<Item>> = BTreeMap::new();
    let mut once = Vec::new();
    for item in all {
        match Event::of(&item) {
            Some(event) => same.entry(event).or_default().push(item),
            None => once.push(item),
        }
    }
    for (event, items) in same {
        if event.happens_only_once() {
            once.extend(items.into_iter().reduce(both));
        } else {
            once.extend(in_pairs(items));
        }
    }
    once.sort_by_key(|item| (item.at.is_none(), item.at));
    once
}

/// What two items have in common if they can be the same.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    Moved(StoryKey, String),
    AnsweredOnStory(StoryKey),
    AnsweredOnPr(String, u32),
    Reviewed(String, u32),
    Deployed(String, u64, Vec<String>),
    Committed(String, String),
    Opened(String, u32),
    Merged(String, u32),
}

impl Event {
    /// `None` if nobody can tell, because the story is unknown.
    fn of(item: &Item) -> Option<Self> {
        let pr = |pr: &PrId| (pr.repo.to_lowercase(), pr.number);
        Some(match &item.done {
            Done::Moved { to } => Self::Moved(item.story.clone()?, to.trim().to_lowercase()),
            Done::Answered(Place::Story) => Self::AnsweredOnStory(item.story.clone()?),
            Done::Answered(Place::Pr(id)) => {
                let (repo, number) = pr(id);
                Self::AnsweredOnPr(repo, number)
            }
            Done::Reviewed { pr: id, .. } => {
                let (repo, number) = pr(id);
                Self::Reviewed(repo, number)
            }
            Done::Deployed {
                repo,
                run,
                environments,
            } => {
                let names = environments.iter().map(|name| name.to_lowercase());
                let mut names: Vec<String> = names.collect();
                names.sort();
                Self::Deployed(repo.to_lowercase(), *run, names)
            }
            Done::Committed { repo, sha, .. } => {
                Self::Committed(repo.to_lowercase(), sha.0.clone())
            }
            Done::Opened { pr: id, .. } => {
                let (repo, number) = pr(id);
                Self::Opened(repo, number)
            }
            Done::Merged { pr: id, .. } => {
                let (repo, number) = pr(id);
                Self::Merged(repo, number)
            }
        })
    }

    fn happens_only_once(&self) -> bool {
        matches!(
            self,
            Self::Committed(..) | Self::Opened(..) | Self::Merged(..)
        )
    }
}

/// For what can happen again. Each entry of the service stands for one of the log at
/// most, and two of the same source are never the same.
fn in_pairs(items: Vec<Item>) -> Vec<Item> {
    let is_ours = |item: &Item| item.source == Source::Log;
    let (mut ours, mut theirs): (Vec<_>, Vec<_>) = items.into_iter().partition(is_ours);
    ours.sort_by_key(|item| item.at);
    // One without a time comes last: it can be anything that is left.
    theirs.sort_by_key(|item| (item.at.is_none(), item.at));
    let mut left = Vec::new();
    for item in ours {
        // The first one that fits. The nearest one could be all that a later item has.
        match theirs.iter().position(|other| can_be_same(&item, other)) {
            Some(place) => left.push(both(item, theirs.remove(place))),
            None => left.push(item),
        }
    }
    left.extend(theirs);
    left
}

fn can_be_same(ours: &Item, theirs: &Item) -> bool {
    let is_near = match (ours.at, theirs.at) {
        (Some(one), Some(other)) => one.duration_since(other).abs() <= NEAR,
        _ => true,
    };
    let is_same_verdict = match (&ours.done, &theirs.done) {
        // Somebody can have taken its weight away since then.
        (Done::Reviewed { verdict: one, .. }, Done::Reviewed { verdict: other, .. }) => {
            one == other || *other == Verdict::Dismissed
        }
        _ => true,
    };
    is_near && is_same_verdict
}

/// One item for the same thing. The service knows best, except for who did it: agents
/// have the user's login there.
fn both(one: Item, other: Item) -> Item {
    let (main, other) = match (one.source, other.source) {
        (Source::Log, Source::Service) => (other, one),
        _ => (one, other),
    };
    let who = match (main.who, other.who) {
        (agent @ Who::Agent(_), _) | (_, agent @ Who::Agent(_)) => agent,
        (with @ Who::With(_), _) | (_, with) => with,
    };
    Item {
        at: main.at.or(other.at),
        who,
        story: main.story.or(other.story),
        done: main.done,
        link: main.link.or(other.link),
        source: main.source,
    }
}
