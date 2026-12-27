//! The time that the user logged on a story.

use jiff::Timestamp;
use serde_json::Value;

use super::super::details::path;
use super::super::wire::{list, number, time};
use super::stories::Touched;
use super::{Asking, Got, Known, MOST_PAGES, TOO_LONG};
use crate::domain::StoryKey;
use crate::domain::report::{Day, Hours, HoursSource};
use crate::ports::PortError;

/// A story can't have more.
const PAGE: &str = "5000";

pub(super) async fn read(asking: &Asking<'_>, story: &Touched) -> Got<Hours> {
    let mut got = Got::new();
    let mut known = Known::default();
    let mut add = |got: &mut Got<Hours>, entries: &[Value]| {
        for entry in entries.iter().filter(|entry| asking.is_mine(entry)) {
            if known.has(entry) {
                continue;
            }
            match hours(&story.key, entry) {
                Some((at, hours)) if asking.time.contains(&at) => got.found.push(hours),
                Some(_) => {}
                None => got.has_odd_entry(),
            }
        }
    };
    if let Some(all) = &story.work {
        add(&mut got, all);
        return got;
    }
    let mut start = 0;
    for _ in 0..MOST_PAGES {
        let (entries, total) = match page(asking, &story.key, start).await {
            Ok(page) => page,
            Err(why) => {
                got.problem = Some(why);
                return got;
            }
        };
        start += entries.len() as u64;
        add(&mut got, &entries);
        if entries.is_empty() || total.is_some_and(|total| start >= total) {
            return got;
        }
    }
    got.problem = Some(PortError::Other(TOO_LONG.into()));
    got
}

async fn page(
    asking: &Asking<'_>,
    key: &StoryKey,
    start: u64,
) -> Result<(Vec<Value>, Option<u64>), PortError> {
    let path = format!("{}/worklog", path(key)?);
    // A little more, since nobody says whether the ends count too.
    let after = (asking.time.start.as_millisecond() - 1).to_string();
    let before = (asking.time.end.as_millisecond() + 1).to_string();
    let start = start.to_string();
    let query = [
        ("startAt", &*start),
        ("maxResults", PAGE),
        ("startedAfter", &after),
        ("startedBefore", &before),
    ];
    let page = asking.client.read::<Value>(&path, &query);
    let mut page = asking.before_end(page).await?;
    let entries = list(&mut page, "/worklogs")?;
    Ok((entries, number(&page["total"])))
}

fn hours(key: &StoryKey, entry: &Value) -> Option<(Timestamp, Hours)> {
    let at = time(&entry["started"])?;
    let minutes = number(&entry["timeSpentSeconds"])? / 60;
    let hours = Hours {
        story: key.clone(),
        day: Day::At(at),
        minutes: u32::try_from(minutes).ok()?,
        source: HoursSource::Jira,
    };
    Some((at, hours))
}
