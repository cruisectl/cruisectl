//! Puts the facts of all sources together, with everything once.

use std::collections::BTreeMap;

use super::pairs::partners;
use super::{Day, Done, Facts, Item, NEAR, Period, Place, Report, Source, StoryLine, To, Who};
use crate::domain::{PrId, StoryKey, Verdict};

impl Report {
    /// The stories keep the order in which the sources name them.
    pub fn new(period: Period, sources: Vec<Facts>) -> Self {
        let mut all = Facts::default();
        for source in sources {
            all.stories.extend(source.stories);
            all.items.extend(source.items);
            all.undone.extend(source.undone);
            all.hours.extend(source.hours);
            all.agent_time.extend(source.agent_time);
            all.names.extend(source.names);
            for unread in source.unread {
                if !all.unread.contains(&unread) {
                    all.unread.push(unread);
                }
            }
        }
        all.stories = known_once(all.stories);
        all.items = done_once(all.items, std::mem::take(&mut all.undone));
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

/// An item, and whether it was undone or is the undoing.
type Known = (Item, bool);

/// In the order in which it was done, with what has no time at the end.
fn done_once(items: Vec<Item>, undone: Vec<Item>) -> Vec<Item> {
    let mut same: BTreeMap<Event, Vec<Known>> = BTreeMap::new();
    let mut once: Vec<Known> = Vec::new();
    let items = items.into_iter().map(|item| (item, false));
    for known in items.chain(undone.into_iter().map(|item| (item, true))) {
        match Event::of(&known.0) {
            Some(event) => same.entry(event).or_default().push(known),
            None => once.push(known),
        }
    }
    for (event, items) in same {
        if event.happens_only_once() {
            once.extend(items.into_iter().reduce(both));
        } else {
            once.extend(in_pairs(items));
        }
    }
    let left = once.into_iter().filter(|(_, is_undone)| !is_undone);
    let mut left: Vec<Item> = left.map(|(item, _)| item).collect();
    left.sort_by_key(|item| (item.at.is_none(), item.at));
    left
}

/// What two items have in common if they can be the same.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Event {
    Moved(StoryKey),
    AnsweredOnStory(StoryKey),
    AnsweredOnPr(String, u32),
    Reviewed(String, u32),
    Deployed(String, u64, Vec<String>),
    /// Its ID is the same in every repo.
    Committed(String),
    Opened(String, u32),
    Merged(String, u32),
}

impl Event {
    /// `None` if nobody can tell, because the story is unknown.
    fn of(item: &Item) -> Option<Self> {
        let pr = |pr: &PrId| (pr.repo.to_lowercase(), pr.number);
        Some(match &item.done {
            Done::Moved(_) => Self::Moved(item.story.clone()?),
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
            Done::Committed { sha, .. } => Self::Committed(sha.0.clone()),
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
fn in_pairs(items: Vec<Known>) -> Vec<Known> {
    let is_ours = |(item, _): &Known| item.source == Source::Log;
    let (ours, theirs): (Vec<_>, Vec<_>) = items.into_iter().partition(is_ours);
    let way = |one: usize, other: usize| way(&ours[one].0, &theirs[other].0);
    let partners = partners(ours.len(), theirs.len(), way);
    let mut theirs: Vec<Option<Known>> = theirs.into_iter().map(Some).collect();
    let mut left = Vec::new();
    for (item, partner) in ours.into_iter().zip(partners) {
        let partner = partner.and_then(|place| theirs[place].take());
        left.push(match partner {
            Some(partner) => both(item, partner),
            None => item,
        });
    }
    left.extend(theirs.into_iter().flatten());
    left
}

/// How far they are apart, if they can be the same. It is the square of the milliseconds,
/// or two pairs that cross would be as good as two in their order whenever the clocks differ
/// by more than the time between the two.
fn way(ours: &Item, theirs: &Item) -> Option<i64> {
    let can_be_same = match (&ours.done, &theirs.done) {
        (Done::Moved(one), Done::Moved(other)) => is_same_place(one, other),
        // Somebody can have taken its weight away since then.
        (Done::Reviewed { verdict: one, .. }, Done::Reviewed { verdict: other, .. }) => {
            one == other || *other == Verdict::Dismissed
        }
        _ => true,
    };
    let way = match (ours.at, theirs.at) {
        (Some(one), Some(other)) => Some(one.duration_since(other).abs()),
        _ => None,
    };
    let is_near = way.is_none_or(|way| way <= NEAR);
    // One without a time can be anything, so all others are nearer.
    let way = way.unwrap_or(NEAR * 2);
    let way = i64::try_from(way.as_millis()).ok()?.checked_pow(2)?;
    (can_be_same && is_near).then_some(way)
}

fn is_same_place(ours: &To, theirs: &To) -> bool {
    let small = |name: &str| name.trim().to_lowercase();
    let (To::Status(there) | To::Column { name: there, .. }) = theirs;
    let there = small(there);
    match ours {
        To::Status(name) => small(name) == there,
        To::Column { name, statuses } => {
            // Of the two mistakes, a move that is there twice is the worse one.
            statuses.is_empty()
                || small(name) == there
                || statuses.iter().any(|x| small(x) == there)
        }
    }
}

/// One item for the same thing. The service knows best, except for who did it: agents
/// have the user's login there.
fn both((one, is_undone): Known, (other, is_other_undone): Known) -> Known {
    let (main, other) = match (one.source, other.source) {
        (Source::Log, Source::Service) => (other, one),
        _ => (one, other),
    };
    let who = match (main.who, other.who) {
        (agent @ Who::Agent(_), _) | (_, agent @ Who::Agent(_)) => agent,
        (with @ Who::With(_), _) | (_, with) => with,
    };
    let item = Item {
        at: main.at.or(other.at),
        who,
        story: main.story.or(other.story),
        done: main.done,
        link: main.link.or(other.link),
        source: main.source,
    };
    (item, is_undone || is_other_undone)
}
