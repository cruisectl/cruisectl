//! What the user did in some time, also outside of cruisectl.
//!
//! Jira has no list of that. So a search finds the stories that changed since then,
//! and each of them tells what happened to it. Whatever can't be read is named, and
//! the rest stays.

use std::collections::{HashSet, VecDeque};
use std::ops::Range;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use serde_json::Value;
use tokio::time::{Instant, timeout_at};

use self::stories::{Stories, Touched};
use super::client::Client;
use super::wire::{self, ends_all, text};
use super::worklog::{TIME_IS_OFF, is_off};
use super::writer::Writer;
use crate::domain::report::{Facts, Hours, Item, Missing, StoryLine, Unread};
use crate::domain::{IssueId, StoryKey};
use crate::ports::{LOOK_LIMIT, PortError};

mod changes;
mod comments;
mod stories;
mod worklogs;

/// For everything together. After [`LOOK_LIMIT`] nobody waits any more, and nothing
/// of it would be left.
const LIMIT: Duration = Duration::from_secs(28);
const _: () = assert!(LIMIT.as_secs() < LOOK_LIMIT.as_secs());
const TOO_SLOW: &str = "Jira didn't answer in time.";

/// More than any story needs. A list that goes on after that has no end.
const MOST_PAGES: usize = 20;
const TOO_LONG: &str = "Jira's list was too long to read all of it.";
const UNREADABLE: &str = "A part of Jira's answer couldn't be read.";

/// How many stories a message names before it counts the others.
const MOST_KEYS: usize = 3;

/// What all requests share.
struct Asking<'a> {
    client: &'a Client,
    /// The ID of the user.
    me: &'a str,
    /// The host name for the addresses that people open.
    site: &'a str,
    time: &'a Range<Timestamp>,
    end: Instant,
}

impl Asking<'_> {
    async fn before_end<T, E: Into<PortError>>(
        &self,
        asked: impl Future<Output = Result<T, E>>,
    ) -> Result<T, PortError> {
        before(self.end, asked).await
    }

    fn is_mine(&self, entry: &Value) -> bool {
        text(&entry["author"]["accountId"]).as_deref() == Some(self.me)
    }

    fn address(&self, key: &StoryKey) -> String {
        format!("https://{}/browse/{key}", self.site)
    }
}

/// Gives up at that time.
pub(super) async fn before<T, E: Into<PortError>>(
    end: Instant,
    asked: impl Future<Output = Result<T, E>>,
) -> Result<T, PortError> {
    let too_slow = || PortError::NoAnswer(TOO_SLOW.into());
    // Else the request could still be sent, and nobody would wait for its answer.
    if Instant::now() >= end {
        return Err(too_slow());
    }
    let answer = timeout_at(end, asked).await;
    answer.map_err(|_| too_slow())?.map_err(Into::into)
}

/// What one list has told. After a problem it lacks something.
struct Got<T> {
    found: Vec<T>,
    problem: Option<PortError>,
}

impl<T> Got<T> {
    fn new() -> Self {
        Self {
            found: Vec::new(),
            problem: None,
        }
    }

    /// Something that belongs here has an odd form. A problem that is known already
    /// says more.
    fn has_odd_entry(&mut self) {
        let odd = || PortError::Other(UNREADABLE.into());
        self.problem.get_or_insert_with(odd);
    }
}

/// The IDs of entries that were there already. Entries move to another page if somebody
/// adds or deletes one meanwhile.
#[derive(Default)]
struct Known(HashSet<String>);

impl Known {
    fn has(&mut self, entry: &Value) -> bool {
        text(&entry["id"]).is_some_and(|id| !self.0.insert(id))
    }
}

/// The documentation promises a text, but the changes of many stories come with
/// milliseconds.
pub(super) fn moment(value: &Value) -> Option<Timestamp> {
    match value.as_i64() {
        Some(milliseconds) => Timestamp::from_millisecond(milliseconds).ok(),
        None => wire::time(value),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Work,
    Comments,
}

impl Part {
    fn missing(self) -> Missing {
        match self {
            Self::Work => Missing::Hours,
            Self::Comments => Missing::Answers,
        }
    }

    /// Whether it came with the search, so that nothing has to be asked.
    fn is_here(self, story: &Touched) -> bool {
        match self {
            Self::Work => story.work.is_some(),
            Self::Comments => story.comments.is_some(),
        }
    }
}

/// What the lanes have to do, and what they have found.
#[derive(Default)]
struct Lanes<'a> {
    open: VecDeque<(Part, &'a Touched)>,
    hours: Vec<Hours>,
    answers: Vec<Item>,
    problems: Vec<(Part, StoryKey, PortError)>,
}

impl Lanes<'_> {
    fn note(&mut self, part: Part, key: &StoryKey, problem: Option<PortError>) {
        let Some(problem) = problem else {
            return;
        };
        self.end_after(&problem);
        self.problems.push((part, key.clone(), problem));
    }

    /// Asks for nothing else if all others would only hear the same.
    fn end_after(&mut self, problem: &PortError) {
        if ends_all(problem) {
            let open = std::mem::take(&mut self.open).into_iter();
            let same = open.map(|(part, story)| (part, story.key.clone(), problem.clone()));
            self.problems.extend(same);
        }
    }
}

impl Writer<'_> {
    pub(super) async fn activity(
        &self,
        site: &str,
        time: &Range<Timestamp>,
    ) -> Result<Facts, PortError> {
        let asking = Asking {
            client: self.client,
            me: self.me,
            site,
            time,
            end: Instant::now() + LIMIT,
        };
        let outline = asking.before_end(self.outline()).await?;
        // The searches may not know yet what we changed a moment ago.
        let recent: Vec<IssueId> = self.own.ids(self.now());
        // If nobody knows it soon, the stories tell.
        let is_off = is_off(self.client, self.memory).await;
        let Stories { got, without_hours } =
            stories::read(&asking, &outline.projects, &recent).await?;
        let Got { found, problem } = got;
        let mut facts = Facts::default();
        facts.unread.extend(problem.map(|why| Unread {
            what: Missing::Stories,
            place: None,
            why: why.to_string(),
        }));
        if is_off {
            facts.unread.push(Unread {
                what: Missing::Hours,
                place: None,
                why: TIME_IS_OFF.into(),
            });
        } else if let Some(why) = without_hours {
            facts.unread.push(Unread {
                what: Missing::Hours,
                place: None,
                why: format!("Some of it may be missing, because a search for it failed: {why}"),
            });
        }

        let work = found.iter().filter(|_| !is_off);
        let work = work.map(|story| (Part::Work, story));
        let comments = found.iter().map(|story| (Part::Comments, story));
        let is_here = |(part, story): &(Part, &Touched)| part.is_here(story);
        let (here, open): (VecDeque<_>, _) = work.chain(comments).partition(is_here);
        let lanes = Mutex::new(Lanes {
            open,
            ..Lanes::default()
        });
        // Nothing that is here already gets lost if Jira doesn't answer any more.
        for (part, story) in here {
            go_to(&asking, &lanes, part, story).await;
        }
        let first = async {
            let moves = changes::read(&asking, &found).await;
            if let Some(why) = &moves.problem {
                lock(&lanes).end_after(why);
            }
            go_through(&asking, &lanes).await;
            moves
        };
        let lane = || go_through(&asking, &lanes);
        // The client sends four requests at once, and the board needs one of them.
        let (moves, (), ()) = tokio::join!(first, lane(), lane());
        facts.items = moves.found;
        if let Some(why) = moves.problem {
            facts.unread.push(unread(Missing::Moves, None, why)?);
        }
        let lanes = lanes.into_inner().unwrap_or_else(PoisonError::into_inner);
        facts.hours = lanes.hours;
        facts.items.extend(lanes.answers);
        facts.unread.extend(together(lanes.problems, &found)?);
        // The answers come in any order.
        let place = |key: &StoryKey| found.iter().position(|story| story.key == *key);
        facts.hours.sort_by_key(|hours| place(&hours.story));
        facts
            .items
            .sort_by_key(|item| (item.at, item.story.as_ref().and_then(place)));
        facts.stories = lines(&asking, found, &facts);
        Ok(facts)
    }
}

/// Reads one part of one story after the other, until none is left.
async fn go_through(asking: &Asking<'_>, lanes: &Mutex<Lanes<'_>>) {
    loop {
        let next = lock(lanes).open.pop_front();
        let Some((part, story)) = next else {
            return;
        };
        go_to(asking, lanes, part, story).await;
    }
}

async fn go_to(asking: &Asking<'_>, lanes: &Mutex<Lanes<'_>>, part: Part, story: &Touched) {
    let problem = match part {
        Part::Work => {
            let work = worklogs::read(asking, story).await;
            lock(lanes).hours.extend(work.found);
            work.problem
        }
        Part::Comments => {
            let answers = comments::read(asking, story).await;
            lock(lanes).answers.extend(answers.found);
            answers.problem
        }
    };
    lock(lanes).note(part, &story.key, problem);
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A login that doesn't work is no gap: the user has to do something about it first.
fn unread(what: Missing, place: Option<String>, why: PortError) -> Result<Unread, PortError> {
    if matches!(why, PortError::Login { .. }) {
        return Err(why);
    }
    let why = why.to_string();
    Ok(Unread { what, place, why })
}

/// One line for all stories with the same problem.
fn together(
    mut problems: Vec<(Part, StoryKey, PortError)>,
    stories: &[Touched],
) -> Result<Vec<Unread>, PortError> {
    let place = |key: &StoryKey| stories.iter().position(|story| story.key == *key);
    problems.sort_by_key(|(part, key, _)| (*part, place(key)));
    let mut groups: Vec<(Missing, PortError, Vec<StoryKey>)> = Vec::new();
    for (part, key, why) in problems {
        let what = part.missing();
        let same = groups.iter_mut();
        let mut same = same.filter(|(other, reason, _)| *other == what && *reason == why);
        match same.next() {
            Some((_, _, keys)) => keys.push(key),
            None => groups.push((what, why, vec![key])),
        }
    }
    let unread = groups.into_iter().map(|(what, why, keys)| {
        let named: Vec<&str> = keys.iter().take(MOST_KEYS).map(|key| &*key.0).collect();
        let mut place = named.join(", ");
        if keys.len() > MOST_KEYS {
            place = format!("{place} and {} more", keys.len() - MOST_KEYS);
        }
        unread(what, Some(place), why)
    });
    unread.collect()
}

/// Only the stories that something is said about.
fn lines(asking: &Asking<'_>, stories: Vec<Touched>, facts: &Facts) -> Vec<StoryLine> {
    let items = facts.items.iter().filter_map(|item| item.story.as_ref());
    let hours = facts.hours.iter().map(|hours| &hours.story);
    let named: HashSet<&StoryKey> = items.chain(hours).collect();
    let stories = stories.into_iter();
    let stories = stories.filter(|story| named.contains(&story.key));
    let line = |story: Touched| StoryLine {
        link: Some(asking.address(&story.key)),
        title: story.title,
        key: story.key,
    };
    stories.map(line).collect()
}
