//! The stories that the user gave another status.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::super::client::Question;
use super::super::wire::{list, number, text};
use super::stories::Touched;
use super::{Asking, Got, Known, MOST_PAGES, TOO_LONG, moment};
use crate::domain::StoryKey;
use crate::domain::report::{Done, Item, Source, To, Who};
use crate::ports::PortError;

const STATUS: &str = "status";
/// Many at once: smaller pages are known to repeat entries.
const PAGE: usize = 1000;

/// Jira can't filter these by their time or by who did it.
pub(super) async fn read(asking: &Asking<'_>, stories: &[Touched]) -> Got<Item> {
    let mut got = Got::new();
    if stories.is_empty() {
        return got;
    }
    let ids: Vec<&str> = stories.iter().map(|story| &*story.id.0).collect();
    let keys = stories.iter().map(|story| (&*story.id.0, &story.key));
    let keys: HashMap<&str, &StoryKey> = keys.collect();
    let mut body = json!({"issueIdsOrKeys": ids, "fieldIds": [STATUS], "maxResults": PAGE});
    let mut known = Known::default();
    for _ in 0..MOST_PAGES {
        let page = asking
            .client
            .read_by_post::<Value>(Question::CHANGES, &body);
        let page = asking.before_end(page).await;
        let page = page.and_then(|mut page| Ok((list(&mut page, "/issueChangeLogs")?, page)));
        let (logs, page) = match page {
            Ok(page) => page,
            Err(why) => {
                got.problem = Some(why);
                return got;
            }
        };
        for log in &logs {
            let id = number(&log["issueId"]).map(|id| id.to_string());
            let key = id.and_then(|id| keys.get(&*id));
            let (Some(key), Some(entries)) = (key, log["changeHistories"].as_array()) else {
                got.has_odd_entry();
                continue;
            };
            for entry in entries.iter().filter(|entry| asking.is_mine(entry)) {
                if !known.has(entry) {
                    add(asking, &mut got, key, entry);
                }
            }
        }
        match page["nextPageToken"].as_str() {
            Some(next) => body["nextPageToken"] = json!(next),
            None => return got,
        }
    }
    got.problem = Some(PortError::Other(TOO_LONG.into()));
    got
}

fn add(asking: &Asking<'_>, got: &mut Got<Item>, key: &StoryKey, entry: &Value) {
    let Some(at) = moment(&entry["created"]) else {
        got.has_odd_entry();
        return;
    };
    if !asking.time.contains(&at) {
        return;
    }
    let Some(items) = entry["items"].as_array() else {
        got.has_odd_entry();
        return;
    };
    let is_status = |item: &&Value| item["fieldId"] == STATUS || item["field"] == STATUS;
    for item in items.iter().filter(is_status) {
        // The other name, `to`, has only the ID.
        match text(&item["toString"]) {
            Some(name) => got.found.push(Item {
                at: Some(at),
                who: Who::Me,
                story: Some(key.clone()),
                done: Done::Moved(To::Status(name)),
                link: None,
                source: Source::Service,
            }),
            None => got.has_odd_entry(),
        }
    }
}
