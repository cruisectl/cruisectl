//! Issues against a GitHub that has some repos. Time is paused.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use super::*;
use crate::domain::{IssueId, Spot};
use crate::github::fake::{API, Data, Fake, Reply, Seen};
use crate::github::tests::start;
use crate::ports::{Moving, Place};

/// A status of GitHub's own.
pub(super) fn planning(id: &str, name: &str, key: &str, state: &str) -> Value {
    json!({"id": id, "name": name, "category": {"key": key, "state": state}})
}

pub(super) fn all_statuses() -> Vec<Value> {
    vec![
        planning("S1", "Backlog", "backlog", "OPEN"),
        planning("S2", "Todo", "planned", "OPEN"),
        planning("S3", "In progress", "started", "OPEN"),
        planning("S4", "In review", "started", "OPEN"),
        planning("S6", "Not planned", "not_planned", "CLOSED"),
        planning("S5", "Done", "completed", "CLOSED"),
    ]
}

pub(super) fn time(hours_ago: i64) -> String {
    (Timestamp::now() - SignedDuration::from_hours(hours_ago)).to_string()
}

pub(super) fn user(id: u64, login: &str) -> Value {
    json!({"__typename": "User", "databaseId": id, "login": login})
}

/// An open issue as the list has it. The higher its number, the newer it is.
pub(super) fn issue(number: u32) -> Value {
    json!({
        "id": format!("I_{number}"),
        "number": number,
        "title": "Round the totals",
        "createdAt": time(100_000 - i64::from(number)),
        "updatedAt": time(50),
        "closedAt": null,
        "state": "OPEN",
        "stateReason": null,
        "issueType": null,
        "parent": null,
        "assignedActors": {"nodes": []},
        "labels": {"nodes": []},
        "milestone": null,
        "status": null,
    })
}

pub(super) fn with(mut issue: Value, changes: &Value) -> Value {
    for (name, value) in changes.as_object().expect("an object") {
        issue[name] = value.clone();
    }
    issue
}

pub(super) fn closed(number: u32, hours_ago: i64) -> Value {
    let at = time(hours_ago);
    let state = json!({"state": "CLOSED", "stateReason": "COMPLETED", "closedAt": at});
    with(issue(number), &state)
}

/// What a repo has, and what goes wrong with it.
pub(super) struct Repo {
    pub issues: Vec<Value>,
    pub statuses: Option<Vec<Value>>,
    pub has_issues: bool,
    /// The answer instead of a list.
    pub broken: Option<Reply>,
    /// Errors as pairs of type and path, beside the lists of open issues.
    pub errors: Vec<(&'static str, &'static str)>,
    /// These become `null` in the lists.
    pub left_out: Vec<u32>,
    /// How long each page takes.
    pub takes: Duration,
    /// GitHub always names this cursor for the next page.
    pub cursor: Option<&'static str>,
}

impl Default for Repo {
    fn default() -> Self {
        Self {
            issues: Vec::new(),
            statuses: Some(all_statuses()),
            has_issues: true,
            broken: None,
            errors: Vec::new(),
            left_out: Vec::new(),
            takes: Duration::ZERO,
            cursor: None,
        }
    }
}

impl Repo {
    pub fn of(issues: Vec<Value>) -> Self {
        Self {
            issues,
            ..Self::default()
        }
    }

    pub fn list(&self, name: &str, asked: &Value) -> Reply {
        if let Some(reply) = &self.broken {
            return reply.clone();
        }
        let since: Timestamp = asked["since"]
            .as_str()
            .expect("a time")
            .parse()
            .expect("one");
        let changed = |issue: &Value| -> Timestamp {
            let at = issue["updatedAt"].as_str().expect("a time");
            at.parse().expect("a time")
        };
        let has_state = |issue: &&Value| asked["states"][0] == issue["state"];
        let found = self.issues.iter().filter(has_state);
        let mut found: Vec<_> = found.filter(|issue| changed(issue) >= since).collect();
        found.sort_by_key(|issue| std::cmp::Reverse(issue["createdAt"].to_string()));
        let start = asked["after"]
            .as_str()
            .map_or(0, |at| at.parse().unwrap_or(0));
        let first = usize::try_from(asked["first"].as_u64().expect("a number")).expect("small");
        let end = found.len().min(start + first);
        let is_left_out = |issue: &Value| self.left_out.iter().any(|of| issue["number"] == *of);
        let nodes: Vec<_> = found[start..end]
            .iter()
            .map(|issue| Some(issue).filter(|issue| !is_left_out(issue)))
            .collect();
        let cursor = self.cursor.map_or(end.to_string(), String::from);
        let statuses = self.statuses.as_ref();
        let data = json!({"repository": {
            "nameWithOwner": name,
            "hasIssuesEnabled": self.has_issues,
            "planningStatuses": statuses.map(|nodes| json!({"nodes": nodes})),
            "issues": {
                "pageInfo": {
                    "hasNextPage": self.cursor.is_some() || end < found.len(),
                    "endCursor": cursor,
                },
                "nodes": nodes,
            },
        }});
        let is_open = asked["states"][0] == "OPEN";
        let errors = if is_open { &*self.errors } else { &[] };
        Reply::graph(&data, errors).after(self.takes)
    }
}

pub(super) struct World {
    pub fake: Fake,
    pub repos: Arc<Mutex<HashMap<String, Repo>>>,
    pub issues: Issues,
}

impl World {
    pub async fn new(repos: Vec<(&str, Repo)>) -> Self {
        let names = repos.iter().map(|(name, _)| (*name).into()).collect();
        let repos = repos.into_iter().map(|(name, repo)| (name.into(), repo));
        let repos: Arc<Mutex<HashMap<String, Repo>>> = Arc::new(Mutex::new(repos.collect()));
        let lists = repos.clone();
        let data = Data::default()
            .person("ghp_made-up-by-alex", 101, "alex")
            .answers("Issues", move |asked| {
                let part = |key: &str| asked[key].as_str().expect("a name");
                let name = format!("{}/{}", part("owner"), part("name"));
                lists.lock().expect("lock")[&name].list(&name, asked)
            });
        let (fake, client) = start(data).await;
        let issues = Issues::new(client, names);
        Self {
            fake,
            repos,
            issues,
        }
    }

    /// Only `shop/pay`, with these issues.
    pub async fn pay(issues: Vec<Value>) -> Self {
        Self::new(vec![("shop/pay", Repo::of(issues))]).await
    }

    /// A repo that these settings don't name.
    pub fn add(&self, name: &str, repo: Repo) {
        self.repos.lock().expect("lock").insert(name.into(), repo);
    }

    pub fn edit(&self, change: impl FnOnce(&mut Repo)) {
        self.edit_repo("shop/pay", change);
    }

    pub fn edit_repo(&self, name: &str, change: impl FnOnce(&mut Repo)) {
        change(
            self.repos
                .lock()
                .expect("lock")
                .get_mut(name)
                .expect("a repo"),
        );
    }

    /// After this, each repo gets another look.
    pub async fn wait(&self) {
        tokio::time::advance(Duration::from_secs(61)).await;
    }

    pub async fn all(&self) -> Fetched {
        let fetched = self.issues.fetch(&Ask::everything()).await;
        fetched.expect("should be read")
    }

    pub async fn next(&self) -> Fetched {
        let fetched = self.issues.fetch(&Ask::default()).await;
        fetched.expect("should be read")
    }

    /// How often GitHub was asked for a list.
    pub fn count(&self) -> usize {
        questions(&self.fake).len()
    }
}

pub(super) fn questions(fake: &Fake) -> Vec<Seen> {
    let is_question =
        |seen: &Seen| seen.url.host_str() == Some(API) && seen.url.path() == "/graphql";
    fake.seen().into_iter().filter(is_question).collect()
}

/// Whoever drags a card has to hear that nothing happened.
#[tokio::test(start_paused = true)]
async fn an_issue_can_not_be_ranked_or_planned_yet() {
    let world = World::pay(vec![issue(1), issue(2)]).await;
    let (id, key) = (IssueId("I_1".into()), StoryKey("shop/pay#1".into()));
    let rank = RankMove {
        id: id.clone(),
        key: key.clone(),
        place: Place::Before(StoryKey("shop/pay#2".into())),
        expected: Spot::default(),
    };
    let ranked = world.issues.rank(&rank).await;
    assert!(matches!(ranked, Err(PortError::NotSent(_))), "{ranked:?}");

    let moving = Moving {
        id,
        key,
        expected: None,
    };
    let change = SprintMove {
        stories: vec![moving],
        to: Some(3),
    };
    let planned = world.issues.set_sprint(&change).await;
    let error = planned.expect_err("refused").error;
    assert!(matches!(error, PortError::NotSent(_)), "{error:?}");
    assert_eq!(world.count(), 0);
}
