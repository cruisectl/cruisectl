//! The comments with which the user answered somebody.

use std::cmp::Reverse;

use jiff::Timestamp;
use serde_json::Value;

use super::super::details::path;
use super::super::wire::{list, number, text, time};
use super::stories::Touched;
use super::{Asking, Got, Known, MOST_PAGES, TOO_LONG};
use crate::domain::StoryKey;
use crate::domain::report::{Done, Item, Place, Source, Who};
use crate::ports::PortError;

/// Jira's own limit.
const PAGE: &str = "100";

struct Comment {
    at: Timestamp,
    id: Option<String>,
    author: Author,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Author {
    Me,
    Somebody,
    /// Nobody answers an app.
    App,
}

/// A comment is an answer if somebody else wrote one before it on the same story. So the
/// first one of a story isn't.
pub(super) async fn read(asking: &Asking<'_>, story: &Touched) -> Got<Item> {
    let mut thread = Got::new();
    let mut known = Known::default();
    if let Some(all) = &story.comments {
        add(asking, &mut thread, &mut known, all);
    } else {
        ask(asking, story, &mut thread, &mut known).await;
    }
    thread.found.sort_by_key(|comment| Reverse(comment.at));
    let mut got = Got {
        found: Vec::new(),
        problem: thread.problem,
    };
    let first = oldest_of_somebody(&thread.found);
    for (place, comment) in thread.found.iter().enumerate() {
        let is_answer = first.is_some_and(|first| place < first);
        if is_answer && is_asked(asking, comment) {
            got.found.push(answer(asking, &story.key, comment));
        }
    }
    got
}

/// From the newest comment on, until all are known that matter.
async fn ask(asking: &Asking<'_>, story: &Touched, thread: &mut Got<Comment>, known: &mut Known) {
    let mut start = 0;
    for _ in 0..MOST_PAGES {
        let (entries, total) = match page(asking, &story.key, start).await {
            Ok(page) => page,
            Err(why) => {
                thread.problem = Some(why);
                return;
            }
        };
        start += entries.len() as u64;
        add(asking, thread, known, &entries);
        let is_last = entries.is_empty() || total.is_some_and(|total| start >= total);
        if is_last || is_enough(asking, &thread.found) {
            return;
        }
    }
    thread.problem = Some(PortError::Other(TOO_LONG.into()));
}

async fn page(
    asking: &Asking<'_>,
    key: &StoryKey,
    start: u64,
) -> Result<(Vec<Value>, Option<u64>), PortError> {
    let path = format!("{}/comment", path(key)?);
    let start = start.to_string();
    let query = [
        ("orderBy", "-created"),
        ("startAt", &*start),
        ("maxResults", PAGE),
    ];
    let page = asking.client.read::<Value>(&path, &query);
    let mut page = asking.before_end(page).await?;
    let entries = list(&mut page, "/comments")?;
    Ok((entries, number(&page["total"])))
}

fn add(asking: &Asking<'_>, thread: &mut Got<Comment>, known: &mut Known, entries: &[Value]) {
    for entry in entries {
        if known.has(entry) {
            continue;
        }
        let author = if asking.is_mine(entry) {
            Author::Me
        } else if entry["author"]["accountType"] == "app" {
            Author::App
        } else {
            Author::Somebody
        };
        match time(&entry["created"]) {
            Some(at) => thread.found.push(Comment {
                at,
                id: text(&entry["id"]),
                author,
            }),
            None => thread.has_odd_entry(),
        }
    }
}

/// Whether older comments make no difference. `thread` has the newest first.
fn is_enough(asking: &Asking<'_>, thread: &[Comment]) -> bool {
    let is_past = thread.last().is_some_and(|x| x.at < asking.time.start);
    let mine = thread.iter().rposition(|x| is_asked(asking, x));
    let is_answer = |mine: usize| oldest_of_somebody(thread).is_some_and(|first| mine < first);
    is_past && mine.is_none_or(is_answer)
}

fn oldest_of_somebody(thread: &[Comment]) -> Option<usize> {
    thread.iter().rposition(|x| x.author == Author::Somebody)
}

fn is_asked(asking: &Asking<'_>, comment: &Comment) -> bool {
    comment.author == Author::Me && asking.time.contains(&comment.at)
}

fn answer(asking: &Asking<'_>, key: &StoryKey, comment: &Comment) -> Item {
    let address = asking.address(key);
    let id = comment.id.as_ref();
    let is_number = |id: &&String| id.chars().all(|c| c.is_ascii_digit());
    let id = id.filter(is_number);
    Item {
        at: Some(comment.at),
        who: Who::Me,
        story: Some(key.clone()),
        done: Done::Answered(Place::Story),
        link: id.map(|id| format!("{address}?focusedCommentId={id}")),
        source: Source::Service,
    }
}
