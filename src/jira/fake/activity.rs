//! What people did in the small Jira: the search for changed stories, and what
//! changed in many stories at once.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::data::{Data, Issue, shown};
use super::writes::body;
use super::{Reply, Seen};

/// Of the comments and of the logged time that come with a story.
const MOST_ENTRIES: usize = 20;

#[derive(Clone)]
pub(crate) struct Activity {
    /// The one of the account, in which Jira reads the dates of a search.
    pub(crate) zone: TimeZone,
    /// Whether every page of changes names a next one.
    pub(crate) is_endless: bool,
    /// Whether a page of changes repeats the last one of the page before.
    pub(crate) repeats: bool,
    /// Whether the times of changes are texts, as the documentation says. The
    /// real Jira sends milliseconds.
    pub(crate) has_texts: bool,
}

impl Activity {
    pub(super) fn new() -> Self {
        Self {
            zone: TimeZone::UTC,
            is_endless: false,
            repeats: false,
            has_texts: false,
        }
    }
}

impl Data {
    pub(super) fn answer_activity(&self, seen: &Seen) -> Option<Reply> {
        match (seen.method.as_str(), seen.url.path()) {
            ("POST", "/rest/api/3/changelog/bulkfetch") => Some(self.changes(seen)),
            ("POST", "/rest/api/3/search/jql") => self.changed_since(seen),
            _ => None,
        }
    }

    /// `None` for any other search.
    fn changed_since(&self, seen: &Seen) -> Option<Reply> {
        let names = ["jql", "fields", "maxResults", "nextPageToken"];
        let asked: Value = serde_json::from_slice(&seen.body).ok()?;
        let query = asked["jql"].as_str()?;
        let query = query.strip_suffix("\" ORDER BY updated DESC")?;
        let (projects, date) = query.split_once("updated >= \"")?;
        let known = [&names[..], &["reconcileIssues"]].concat();
        if let Err(reply) = body(seen, &known) {
            return Some(reply);
        }
        let projects = (!projects.is_empty()).then(|| {
            let list = projects.strip_prefix("project in (");
            let list = list.and_then(|list| list.strip_suffix(") AND "));
            let list = list.expect("a list of projects").split(", ");
            list.map(|x| x.trim_matches('"').to_string())
                .collect::<Vec<_>>()
        });
        let date: Date = date.parse().expect("a date");
        let start = self.activity.zone.to_timestamp(date.at(0, 0, 0, 0));
        let start = start.expect("a day");
        let is_found = |x: &&Issue| {
            let project = x.key.split('-').next().unwrap_or_default();
            let is_asked = projects
                .as_ref()
                .is_none_or(|all| all.iter().any(|x| x == project));
            is_asked && x.updated >= start
        };
        let mut found: Vec<&Issue> = self.issues.iter().filter(is_found).collect();
        found.sort_by_key(|x| std::cmp::Reverse(x.updated));

        let most = asked["maxResults"].as_u64().expect("a number");
        let most = usize::try_from(most).expect("a number").min(self.page);
        let start = asked["nextPageToken"].as_str();
        let start = start.map_or(0, |x| x.parse::<usize>().expect("a token"));
        let fields = asked["fields"].as_array().expect("fields").iter();
        let fields: Vec<&str> = fields.filter_map(Value::as_str).collect();
        let issues = found.iter().skip(start).take(most);
        let issues: Vec<Value> = issues.map(|x| self.with_entries(x, &fields)).collect();
        let end = start + issues.len();
        let mut page = json!({ "issues": issues });
        if end < found.len() {
            page["nextPageToken"] = json!(end.to_string());
        }
        Some(Reply::json(200, &page))
    }

    /// The story with the first of its comments and of its logged time.
    fn with_entries(&self, issue: &Issue, fields: &[&str]) -> Value {
        let mut answer = shown(issue, &fields.join(","));
        let work = &self.posts.work;
        let lists = [
            ("comment", "comments", self.comments.get(&issue.id)),
            ("worklog", "worklogs", work.get(&issue.id)),
        ];
        for (field, name, all) in lists {
            let is_set = issue.fields.get(field).is_some();
            if is_set || !fields.contains(&field) {
                continue;
            }
            let all = all.map(Vec::as_slice).unwrap_or_default();
            let first = &all[..all.len().min(MOST_ENTRIES)];
            answer["fields"][field] = json!({
                name: first, "startAt": 0, "maxResults": MOST_ENTRIES, "total": all.len(),
            });
        }
        answer
    }

    /// The changes of many stories, the oldest first.
    fn changes(&self, seen: &Seen) -> Reply {
        let names = ["issueIdsOrKeys", "fieldIds", "maxResults", "nextPageToken"];
        let asked = match body(seen, &names) {
            Ok(asked) => asked,
            Err(reply) => return reply,
        };
        let ids = asked["issueIdsOrKeys"].as_array().expect("IDs");
        if ids.is_empty() || ids.len() > 1000 {
            return Reply::error(400, "Between 1 and 1000 issues can be asked for.");
        }
        let fields = asked["fieldIds"].as_array().expect("fields");
        let mut all: Vec<(Timestamp, String, Value)> = Vec::new();
        for issue in &self.issues {
            let id = issue.id.to_string();
            if !ids.contains(&json!(id)) {
                continue;
            }
            for entry in &issue.history {
                let mut entry = entry.clone();
                let items = entry["items"].as_array_mut().expect("items");
                items.retain(|item| fields.contains(&item["fieldId"]));
                if items.is_empty() {
                    continue;
                }
                let at = entry["created"].as_str().and_then(|x| x.parse().ok());
                let at: Timestamp = at.unwrap_or_default();
                if !self.activity.has_texts && at != Timestamp::UNIX_EPOCH {
                    entry["created"] = json!(at.as_millisecond());
                }
                all.push((at, id.clone(), entry));
            }
        }
        all.sort_by_key(|(at, id, _)| (*at, id.clone()));

        let start = asked["nextPageToken"].as_str();
        let start = start.map_or(0, |x| x.parse::<usize>().expect("a token"));
        let end = all.len().min(start + self.page);
        let first = if self.activity.repeats {
            start.saturating_sub(1)
        } else {
            start
        };
        let part = all[first.min(end)..end].iter();
        let logs: Vec<Value> = part
            .map(|(_, id, entry)| json!({"issueId": id, "changeHistories": [entry]}))
            .collect();
        let mut page = json!({ "issueChangeLogs": logs });
        if end < all.len() || self.activity.is_endless {
            page["nextPageToken"] = json!(end.to_string());
        }
        Reply::json(200, &page)
    }
}
