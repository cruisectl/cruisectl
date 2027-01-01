//! What people did in the small Jira: the search for changed stories, and what
//! changed in many stories at once.

use std::collections::VecDeque;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::data::{Data, Issue, found_as, shown};
use super::writes::body;
use super::{JiraReply, Reply, Seen};

/// Of the comments and of the logged time that come with a story.
const MOST_ENTRIES: usize = 20;

#[derive(Clone)]
pub struct Activity {
    /// The one of the account, in which Jira reads the dates of a search.
    pub zone: TimeZone,
    /// Whether every page of changes names a next one.
    pub is_endless: bool,
    /// Whether a page of changes repeats the last one of the page before.
    pub repeats: bool,
    /// Whether the times of changes are texts, as the documentation says. The
    /// real Jira sends milliseconds.
    pub has_texts: bool,
    /// What the search for all stories that changed answers first.
    pub once: VecDeque<Reply>,
    /// What a search answers instead whose query starts like this.
    pub for_mine: Option<(&'static str, Reply)>,
    /// What a search answers that also wants comments and logged time.
    pub for_entries: Option<Reply>,
}

impl Default for Activity {
    fn default() -> Self {
        Self::new()
    }
}

impl Activity {
    pub fn new() -> Self {
        Self {
            zone: TimeZone::UTC,
            is_endless: false,
            repeats: false,
            has_texts: false,
            once: VecDeque::new(),
            for_mine: None,
            for_entries: None,
        }
    }
}

fn is_status(items: &[Value]) -> bool {
    items.iter().any(|item| item["fieldId"] == "status")
}

impl Data {
    pub fn answer_activity(&mut self, seen: &Seen) -> Option<Reply> {
        match (seen.method.as_str(), seen.url.path()) {
            ("POST", "/rest/api/3/changelog/bulkfetch") => Some(self.changes(seen)),
            ("POST", "/rest/api/3/search/jql") => self.search_for_activity(seen),
            _ => None,
        }
    }

    /// `None` for any other search.
    fn search_for_activity(&mut self, seen: &Seen) -> Option<Reply> {
        let asked: Value = serde_json::from_slice(&seen.body).ok()?;
        let query = asked["jql"].as_str()?;
        let query = query.strip_suffix(" ORDER BY updated DESC")?;
        let (projects, query) = match query.strip_prefix("project in (") {
            Some(rest) => {
                let (list, query) = rest.split_once(") AND ").expect("a list of projects");
                let list = list.split(", ").map(|x| x.trim_matches('"').to_string());
                (Some(list.collect::<Vec<_>>()), query)
            }
            None => (None, query),
        };
        let names = [
            "jql",
            "fields",
            "maxResults",
            "nextPageToken",
            "reconcileIssues",
        ];
        if let Err(reply) = body(seen, &names) {
            return Some(reply);
        }
        let named = asked["reconcileIssues"].as_array();
        if named.is_some_and(|named| named.len() > 50) {
            return Some(Reply::error(400, "Too many issues to reconcile."));
        }
        let is_for_all = query.starts_with("updated >=");
        if is_for_all && let Some(reply) = self.activity.once.pop_front() {
            return Some(reply);
        }
        if let Some((start, reply)) = &self.activity.for_mine
            && query.starts_with(start)
        {
            return Some(reply.clone());
        }
        let has_entries = asked["fields"].as_array().is_some_and(|x| x.len() > 1);
        if has_entries && let Some(reply) = &self.activity.for_entries {
            return Some(reply.clone());
        }
        // Dates and names, the only ones in quotes.
        let given: Vec<&str> = query.split('"').skip(1).step_by(2).collect();
        let day = |text: &str, more: i64| {
            let day: Date = text.parse().expect("a date");
            let day = day + jiff::Span::new().days(more);
            let start = self.activity.zone.to_timestamp(day.at(0, 0, 0, 0));
            start.expect("a day")
        };
        // A day without a time can mean its first moment, except where it is compared with days.
        let is_in = |entry: &Value, name: &str, who: &str, (from, to): (&str, &str)| {
            let at = entry[name].as_str().and_then(|x| x.parse().ok());
            let whole_days = i64::from(name == "started");
            let is_then = at.is_some_and(|at| day(from, 0) <= at && at < day(to, whole_days));
            is_then && entry["author"]["accountId"] == who
        };
        let is_right = |x: &Issue| match given.as_slice() {
            [from] if query == format!("updated >= \"{from}\"") => x.updated >= day(from, 0),
            [from, to] if query.starts_with("status") => {
                let whole =
                    format!("status CHANGED BY currentUser() DURING (\"{from}\", \"{to}\")");
                assert_eq!(query, whole);
                let is_mine = |x: &&Value| is_in(x, "created", "alex-1", (from, to));
                let mut items = x.history.iter().filter(is_mine).map(|x| &x["items"]);
                items.any(|x| x.as_array().is_some_and(|x| is_status(x)))
            }
            [from, to] => {
                let whole = format!(
                    "worklogAuthor = currentUser() AND worklogDate >= \"{from}\" \
                     AND worklogDate <= \"{to}\""
                );
                assert_eq!(query, whole);
                let mut work = self.posts.work.get(&x.id).into_iter().flatten();
                work.any(|entry| is_in(entry, "started", "alex-1", (from, to)))
            }
            [who, from, to] => {
                let whole = format!("issuekey IN updatedBy(\"{who}\", \"{from}\", \"{to}\")");
                assert_eq!(query, whole);
                let comments = self.comments.get(&x.id).into_iter().flatten();
                let mut entries = comments.chain(&x.history);
                entries.any(|entry| is_in(entry, "created", who, (from, to)))
            }
            _ => panic!("The fake doesn't know this JQL: {query}"),
        };
        let is_found = |x: &&Issue| {
            let project = x.key.split('-').next().unwrap_or_default();
            let is_asked = projects
                .as_ref()
                .is_none_or(|all| all.iter().any(|x| x == project));
            is_asked && is_right(x)
        };
        let mut found: Vec<&Issue> = self.issues.iter().filter(is_found).collect();
        found.sort_by_key(|x| std::cmp::Reverse(x.updated));
        Some(self.page_of(&found, &asked))
    }

    /// The token is the place of the next story.
    fn page_of(&self, found: &[&Issue], asked: &Value) -> Reply {
        let most = asked["maxResults"].as_u64().expect("a number");
        let most = usize::try_from(most).expect("a number").min(self.page);
        let start = asked["nextPageToken"].as_str();
        let start = start.map_or(0, |x| x.parse::<usize>().expect("a token"));
        let fields = asked["fields"].as_array().expect("fields").iter();
        let fields: Vec<&str> = fields.filter_map(Value::as_str).collect();
        let issues = found.iter().skip(start).take(most);
        let issues: Vec<Value> = issues
            .map(|x| found_as(self.with_entries(x, &fields), asked))
            .collect();
        let end = start + issues.len();
        let mut page = json!({ "issues": issues });
        if end < found.len() {
            page["nextPageToken"] = json!(end.to_string());
        }
        Reply::json(200, &page)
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
