//! Projects against a GitHub that has one. Time is paused.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::ToSpan;
use tokio::time::advance;

use super::*;
use crate::domain::IssueId;
use crate::github::fake::{Data, Fake, GitHubReply, Reply, Seen};
use crate::github::issues::Issues;
use crate::github::issues::tests::{
    Repo, all_statuses, closed, issue, planning, questions, user, with,
};
use crate::github::tests::start;
use crate::ports::{Jira, PortError};

fn today() -> Date {
    Offset::UTC.to_datetime(Timestamp::now()).date()
}

fn field(id: &str, name: &str, kind: &str) -> Value {
    json!({"id": id, "name": name, "dataType": kind})
}

fn status(choices: &[(&str, &str)]) -> Value {
    let options = choices
        .iter()
        .map(|(id, name)| json!({"id": id, "name": name}));
    let options: Vec<_> = options.collect();
    with(
        field("F_status", "Status", "SINGLE_SELECT"),
        &json!({"options": options}),
    )
}

/// One of 14 days that started so many days ago.
pub(super) fn iteration(id: &str, title: &str, days_ago: i64) -> Value {
    let starts = today() - days_ago.days();
    json!({"id": id, "title": title, "startDate": starts, "duration": 14})
}

pub(super) fn sprints(iterations: &[Value]) -> Value {
    let all = json!({"configuration": {"iterations": iterations}});
    with(field("F_sprint", "Iteration", "ITERATION"), &all)
}

/// The value of an issue in this iteration.
fn within(iteration: &Value) -> Value {
    let mut value = iteration.clone();
    let id = value["id"].take();
    value.as_object_mut().expect("an object").remove("id");
    with(value, &json!({"iterationId": id}))
}

fn chosen(id: &str, name: &str) -> Value {
    json!({"optionId": id, "name": name})
}

/// An issue of `shop/pay` on the Project, with the values of its fields by their names.
pub(super) fn item(mut issue: Value, values: &Value) -> Value {
    issue["__typename"] = "Issue".into();
    if issue["repository"].is_null() {
        issue["repository"] = json!({"nameWithOwner": "shop/pay"});
    }
    json!({"type": "ISSUE", "content": issue, "values": values})
}

pub(super) fn todo(number: u32) -> Value {
    item(issue(number), &json!({"Status": chosen("O1", "Todo")}))
}

pub(super) fn other(kind: &str, content: &Value) -> Value {
    json!({"type": kind, "content": content, "values": {}})
}

/// What the Project has, and what goes wrong with it.
pub(super) struct Shop {
    pub fields: Vec<Value>,
    pub items: Vec<Value>,
    pub statuses: Option<Vec<Value>>,
    /// The answer to every question about the Project.
    pub broken: Option<Reply>,
    /// The answer to a question for fields.
    pub broken_fields: Option<Reply>,
    /// The answer to a question for items.
    pub broken_items: Option<Reply>,
    /// Errors as pairs of type and path.
    pub errors: Vec<(&'static str, &'static str)>,
    pub field_errors: Vec<(&'static str, &'static str)>,
    /// What the pages say about these fields if that is something else by now.
    pub new_ids: HashMap<&'static str, Value>,
    pub takes: Duration,
    pub cursor: Option<&'static str>,
    /// There is always another page, with a new cursor.
    pub is_endless: bool,
    /// What happens after the first page.
    pub then: Option<fn(&mut Shop)>,
    /// What GitHub says instead of the real number of items.
    pub total: Option<usize>,
    /// The answer to the last look at some items before a change, and errors beside it.
    pub broken_again: Option<Reply>,
    pub errors_again: Vec<(&'static str, &'static str)>,
    /// The answer to every question for the issues of a repo.
    pub broken_repos: Option<Reply>,
    /// What GitHub doesn't change, by the names of the results: the type of the error.
    pub refused: HashMap<&'static str, &'static str>,
    /// The answer to every change, which isn't made then.
    pub refusal: Option<Reply>,
    /// What each change answers after it was made.
    pub lost: Option<Reply>,
}

impl Default for Shop {
    fn default() -> Self {
        Self {
            fields: vec![
                field("F_title", "Title", "TITLE"),
                status(&[("O1", "Todo"), ("O2", "In progress"), ("O3", "Done")]),
            ],
            items: Vec::new(),
            statuses: Some(all_statuses()),
            broken: None,
            broken_fields: None,
            broken_items: None,
            errors: Vec::new(),
            field_errors: Vec::new(),
            new_ids: HashMap::new(),
            takes: Duration::ZERO,
            cursor: None,
            is_endless: false,
            then: None,
            total: None,
            broken_again: None,
            errors_again: Vec::new(),
            broken_repos: None,
            refused: HashMap::new(),
            refusal: None,
            lost: None,
        }
    }
}

impl Shop {
    fn answer(owner: &Value, errors: &[(&str, &str)]) -> Reply {
        Reply::graph(&json!({"repositoryOwner": owner}), errors)
    }

    fn fields(&self) -> Reply {
        if let Some(reply) = self.broken.as_ref().or(self.broken_fields.as_ref()) {
            return reply.clone();
        }
        let owner = json!({
            "planningStatuses": self.statuses.as_ref().map(|nodes| json!({"nodes": nodes})),
            "projectV2": {"id": "PVT_7", "fields": {"nodes": self.fields}},
        });
        Self::answer(&owner, &self.field_errors)
    }

    pub fn items(&self, asked: &Value) -> Reply {
        if let Some(reply) = self.broken.as_ref().or(self.broken_items.as_ref()) {
            return reply.clone();
        }
        let number = |key: &str| usize::try_from(asked[key].as_u64().expect("one")).expect("small");
        let start = asked["after"].as_str();
        let start: usize = start.map_or(0, |at| at.parse().unwrap_or(0));
        let offset = start;
        let start = start.min(self.items.len());
        let end = self.items.len().min(start + number("first"));
        let used = [
            ("status", "hasStatus"),
            ("sprint", "hasSprint"),
            ("estimate", "hasEstimate"),
        ];
        let used = used.iter().filter(|(_, has)| asked[has] == true);
        let used: Vec<_> = used
            .map(|(key, _)| (*key, asked[key].as_str().expect("a name")))
            .collect();
        let nodes = self.items[start..end]
            .iter()
            .zip(start..)
            .map(|(item, place)| {
                if item.is_null() {
                    return Value::Null;
                }
                let id = item["content"]["id"].as_str();
                let id = id.map_or(format!("PVTI_{place}"), |id| format!("PVTI_{id}"));
                let mut node = json!({"id": id, "type": item["type"], "content": item["content"]});
                for (key, name) in &used {
                    node[key] = item["values"][name].clone();
                }
                node
            });
        let next = if self.is_endless { offset + 1 } else { end };
        let mut project = json!({"items": {
            "totalCount": self.total.unwrap_or(self.items.len()),
            "nodes": nodes.collect::<Vec<_>>(),
            "pageInfo": {
                "hasNextPage": self.is_endless || self.cursor.is_some() || end < self.items.len(),
                "endCursor": self.cursor.map_or(next.to_string(), String::from),
            },
        }});
        for (key, name) in &used {
            let field = self.fields.iter().find(|field| field["name"] == **name);
            let id = field.map_or(Value::Null, |field| json!({"id": field["id"]}));
            project[key] = self.new_ids.get(key).cloned().unwrap_or(id);
        }
        Self::answer(&json!({"projectV2": project}), &self.errors).after(self.takes)
    }

    /// In which sprints some items are.
    fn sprints_now(&self, asked: &Value) -> Reply {
        if let Some(reply) = self.broken.as_ref().or(self.broken_again.as_ref()) {
            return reply.clone();
        }
        let ids = asked["items"].as_array().expect("a list");
        let mut errors: Vec<(&str, String)> = Vec::new();
        let nodes = ids.iter().enumerate().map(|(at, id)| {
            let ours = |item: &&Value| {
                let own = item["content"]["id"].as_str();
                own.is_some_and(|own| *id == format!("PVTI_{own}"))
            };
            let Some(item) = self.items.iter().find(ours) else {
                errors.push(("NOT_FOUND", format!("nodes.{at}")));
                return Value::Null;
            };
            let name = asked["sprint"].as_str().expect("a name");
            let is_archived = item["isArchived"] == true;
            json!({"id": id, "isArchived": is_archived, "sprint": item["values"][name]})
        });
        let nodes: Vec<_> = nodes.collect();
        let mut errors: Vec<_> = errors.iter().map(|(kind, path)| (*kind, &**path)).collect();
        errors.extend(&self.errors_again);
        Reply::graph(&json!({"nodes": nodes}), &errors).after(self.takes)
    }

    fn position(&self, item: &Value) -> usize {
        let id = item.as_str().and_then(|id| id.strip_prefix("PVTI_"));
        let id = id.expect("an item");
        let mut items = self.items.iter();
        let at = items.position(|item| item["content"]["id"] == id);
        at.expect("an item of this Project")
    }

    /// Right behind the other one, or to the top.
    fn put(&mut self, item: &Value, after: &Value) {
        let one = self.items.remove(self.position(item));
        let to = if after.is_null() {
            0
        } else {
            self.position(after) + 1
        };
        self.items.insert(to, one);
    }

    fn rank(&mut self, asked: &Value) -> Reply {
        assert_eq!(asked["project"], "PVT_7");
        if let Some(reply) = &self.refusal {
            return reply.clone();
        }
        self.put(&asked["item"], &asked["after"]);
        let made = json!({"made": {"clientMutationId": null}});
        let answer = Reply::graph(&made, &[]).after(self.takes);
        self.lost.clone().unwrap_or(answer)
    }

    /// Several issues get another sprint, or none, and a place.
    fn plan(&mut self, asked: &Value) -> Reply {
        assert_eq!(asked["project"], "PVT_7");
        assert_eq!(asked["field"], "F_sprint");
        if let Some(reply) = &self.refusal {
            return reply.clone();
        }
        let mut of_field = self.fields.iter();
        let field = of_field.find(|field| field["id"] == "F_sprint");
        let all = &field.expect("a field")["configuration"]["iterations"];
        let mut all = all.as_array().expect("a list").iter();
        let to = all.find(|iteration| iteration["id"] == asked["sprint"]);
        let to = to.map_or(Value::Null, within);
        assert_eq!(to.is_null(), asked["sprint"].is_null(), "{asked}");
        let (mut results, mut errors) = (json!({}), Vec::new());
        for number in 0.. {
            let item = &asked[format!("item{number}")];
            if item.is_null() {
                break;
            }
            let (set, place) = (format!("set{number}"), format!("place{number}"));
            if let Some((name, kind)) = self.refused.get_key_value(&*set) {
                errors.push((*kind, *name));
                results[&set] = Value::Null;
            } else {
                let at = self.position(item);
                self.items[at]["values"]["Iteration"] = to.clone();
                results[&set] = json!({"projectV2Item": {"id": item}});
            }
            if asked[format!("moves{number}")] != true {
                continue;
            }
            if let Some((name, kind)) = self.refused.get_key_value(&*place) {
                errors.push((*kind, *name));
                results[&place] = Value::Null;
            } else {
                self.put(item, &asked[format!("after{number}")]);
                results[&place] = json!({"clientMutationId": null});
            }
        }
        let answer = Reply::graph(&results, &errors).after(self.takes);
        self.lost.clone().unwrap_or(answer)
    }
}

/// A change that somebody asks for, and the answer.
type Change = fn(&mut Shop, &Value) -> Reply;

pub(super) struct World {
    pub fake: Fake,
    pub shop: Arc<Mutex<Shop>>,
    pub issues: Issues,
}

impl World {
    /// The Project `shop/7`. The repo `shop/pay` has only issue 99.
    pub async fn new(shop: Shop) -> Self {
        Self::with(shop, "shop/7", vec!["shop/pay".into()]).await
    }

    pub async fn with(shop: Shop, name: &str, repos: Vec<String>) -> Self {
        let shop = Arc::new(Mutex::new(shop));
        let (fields, of_repo) = (shop.clone(), shop.clone());
        let mut data = Data::default()
            .person("ghp_made-up-by-alex", 101, "alex")
            .answers("ProjectFields", move |asked| {
                assert_eq!(*asked, json!({"owner": "shop", "number": 7}));
                fields.lock().expect("lock").fields()
            })
            .answers("Issues", move |asked| {
                let broken = of_repo.lock().expect("lock").broken_repos.clone();
                broken.unwrap_or_else(|| Repo::of(vec![issue(99)]).list("shop/pay", asked))
            });
        for name in ["ProjectItems", "ProjectOrder"] {
            let items = shop.clone();
            data = data.answers(name, move |asked| {
                let mut shop = items.lock().expect("lock");
                let reply = shop.items(asked);
                if let Some(then) = shop.then.take() {
                    then(&mut shop);
                }
                reply
            });
        }
        let again = shop.clone();
        data = data.answers("SprintsNow", move |asked| {
            again.lock().expect("lock").sprints_now(asked)
        });
        let changes: [(&str, Change); 3] = [
            ("Rank", Shop::rank),
            ("Plan", Shop::plan),
            ("Unplan", Shop::plan),
        ];
        for (name, change) in changes {
            let shop = shop.clone();
            data = data.answers(name, move |asked| {
                change(&mut shop.lock().expect("lock"), asked)
            });
        }
        let (fake, client) = start(data).await;
        let issues = Issues::new(client, repos).with_project(name.into());
        Self { fake, shop, issues }
    }

    pub fn edit(&self, change: impl FnOnce(&mut Shop)) {
        change(&mut self.shop.lock().expect("lock"));
    }

    pub async fn all(&self) -> Fetched {
        let fetched = self.issues.fetch(&Ask::everything()).await;
        fetched.expect("should be read")
    }

    async fn next(&self) -> Fetched {
        let fetched = self.issues.fetch(&Ask::default()).await;
        fetched.expect("should be read")
    }

    async fn error(&self) -> String {
        let fetched = self.issues.fetch(&Ask::everything()).await;
        fetched.expect_err("should fail").to_string()
    }

    /// The names of the questions so far.
    pub fn asked(&self) -> Vec<String> {
        let names = questions(&self.fake);
        names.iter().filter_map(Seen::operation).collect()
    }
}

fn data(fetched: &Fetched) -> &JiraData {
    fetched.data.as_ref().expect("data")
}

fn keys(fetched: &Fetched) -> Vec<&str> {
    let stories = &data(fetched).stories;
    stories.iter().map(|story| &*story.key.0).collect()
}

fn columns(fetched: &Fetched) -> Vec<(&str, Vec<&str>)> {
    let columns = data(fetched).columns.iter();
    columns
        .map(|column| {
            let ids = column.statuses.iter().map(|id| &*id.0).collect();
            (&*column.name, ids)
        })
        .collect()
}

fn status_of(fetched: &Fetched, index: usize) -> (&str, &str) {
    let status = &data(fetched).stories[index].status;
    (&status.id.0, &status.name)
}

async fn read(shop: Shop) -> Fetched {
    World::new(shop).await.all().await
}

/// The same from a GitHub that sends what no real one does.
async fn read_strange(shop: Shop) -> Fetched {
    let world = World::new(shop).await;
    world.fake.edit(|github| github.is_strange = true);
    world.all().await
}

pub(super) fn of(items: Vec<Value>) -> Shop {
    Shop {
        items,
        ..Shop::default()
    }
}

/// With a sprint that runs, the next one, and one that is over.
pub(super) fn with_sprints(items: Vec<Value>) -> Shop {
    let mut shop = of(items);
    shop.fields.push(sprints(&[
        iteration("next", "Sprint 9", -11),
        iteration("now", "Sprint 8", 3),
    ]));
    shop
}

pub(super) fn in_sprint(issue: Value, sprint: &Value) -> Value {
    item(
        issue,
        &json!({"Status": chosen("O2", "In progress"), "Iteration": within(sprint)}),
    )
}

#[tokio::test(start_paused = true)]
async fn an_issue_of_a_project_becomes_a_story() {
    let mut shop = with_sprints(Vec::new());
    shop.fields.push(field("F_estimate", "Estimate", "NUMBER"));
    let one = with(
        issue(12),
        &json!({
            "title": "Round\u{1b}[2J the totals",
            "assignedActors": {"nodes": [user(102, "lena")]},
            "repository": {"nameWithOwner": "shop/web"},
        }),
    );
    let values = json!({
        "Status": chosen("O2", "In\u{1b}[2J progress"),
        "Iteration": within(&iteration("now", "Sprint 8", 3)),
        "Estimate": {"number": 2.5},
    });
    shop.items.push(item(one, &values));
    let fetched = read(shop).await;
    let story = &data(&fetched).stories[0];
    assert_eq!(story.id, IssueId("I_12".into()));
    assert_eq!(story.key.0, "shop/web#12");
    assert!(!story.title.contains('\u{1b}'), "{}", story.title);
    assert_eq!(story.assignee.as_ref().expect("somebody").name, "lena");
    assert_eq!(status_of(&fetched, 0), ("project:O2", "In[2J progress"));
    assert_eq!(story.points, Some(2.5));
    assert_eq!(story.sprint, Some(data(&fetched).sprints[0].id));
    assert!(fetched.problems.is_empty(), "{:?}", fetched.problems);
    assert!(fetched.missing.is_empty() && fetched.cut.is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_order_is_the_one_of_the_project() {
    let fetched = read(of(vec![todo(5), todo(9), todo(1)])).await;
    assert_eq!(keys(&fetched), ["shop/pay#5", "shop/pay#9", "shop/pay#1"]);
    let ranks = data(&fetched).stories.iter().map(|story| story.rank);
    assert_eq!(ranks.collect::<Vec<_>>(), [0, 1, 2]);
}

#[tokio::test(start_paused = true)]
async fn all_pages_are_read_in_order() {
    let fetched = read(of((1..=120).map(todo).collect())).await;
    let expected: Vec<_> = (1..=120)
        .map(|number| format!("shop/pay#{number}"))
        .collect();
    assert_eq!(keys(&fetched), expected);
    assert!(fetched.cut.is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_choices_of_the_status_are_the_columns() {
    let fetched = read(of(vec![todo(1), item(issue(2), &json!({}))])).await;
    assert_eq!(data(&fetched).board, BoardKind::BacklogColumn);
    assert_eq!(
        columns(&fetched),
        [
            (
                "No status",
                vec!["project:no-status", "project:open", "project:unread"]
            ),
            ("Todo", vec!["project:O1"]),
            ("In progress", vec!["project:O2"]),
            (
                "Done",
                vec![
                    "project:O3",
                    "project:closed",
                    "project:not-planned",
                    "project:duplicate"
                ]
            ),
        ]
    );
    assert_eq!(status_of(&fetched, 1), ("project:no-status", "No status"));
}

#[tokio::test(start_paused = true)]
async fn a_backlog_column_also_has_what_has_no_status() {
    let mut shop = of(vec![todo(1)]);
    shop.fields = vec![status(&[("O0", "Backlog"), ("O1", "Todo"), ("O3", "Done")])];
    let fetched = read(shop).await;
    let backlog = vec![
        "project:O0",
        "project:no-status",
        "project:open",
        "project:unread",
    ];
    assert_eq!(columns(&fetched)[0], ("Backlog", backlog));
    assert_eq!(columns(&fetched).len(), 3);
}

#[tokio::test(start_paused = true)]
async fn two_choices_with_the_same_name_stay_apart() {
    let mut shop = of(vec![todo(1)]);
    shop.fields = vec![status(&[
        ("O1", "Todo"),
        ("O2", "Review"),
        ("O4", "Review"),
        ("O3", "Done"),
    ])];
    let fetched = read(shop).await;
    assert_eq!(
        columns(&fetched)[2..4],
        [
            ("Review", vec!["project:O2"]),
            ("Review", vec!["project:O4"])
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_choice_that_came_meanwhile_gets_a_column_before_the_last_one() {
    let fetched = read(of(vec![item(
        issue(1),
        &json!({"Status": chosen("O9", "Test")}),
    )]))
    .await;
    let names: Vec<_> = columns(&fetched)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["No status", "Todo", "In progress", "Test", "Done"]);
}

/// The status of the issue itself can differ, but the board on GitHub shows this one.
#[tokio::test(start_paused = true)]
async fn the_status_of_the_project_counts() {
    let own = json!({"status": planning("S3", "In progress", "started", "OPEN")});
    let items = vec![
        item(
            with(issue(1), &own),
            &json!({"Status": chosen("O1", "Todo")}),
        ),
        item(with(issue(2), &own), &json!({})),
    ];
    let fetched = read(of(items)).await;
    assert_eq!(status_of(&fetched, 0), ("project:O1", "Todo"));
    assert_eq!(status_of(&fetched, 1), ("project:no-status", "No status"));
}

/// The column doesn't tell, so the story has to.
#[tokio::test(start_paused = true)]
async fn an_issue_can_be_closed_in_any_column() {
    let in_first = |issue| item(issue, &json!({"Status": chosen("O1", "Todo")}));
    let fetched = read(of(vec![in_first(issue(1)), in_first(closed(2, 5))])).await;

    let stories = data(&fetched).stories.iter();
    let seen: Vec<_> = stories
        .map(|it| {
            let issue = it.on_github.as_ref().expect("an issue");
            (&*it.status.name, issue.is_closed)
        })
        .collect();
    assert_eq!(seen, [("Todo", false), ("Todo", true)]);
}

#[tokio::test(start_paused = true)]
async fn a_status_that_belongs_to_the_issue_is_read_too() {
    let value = json!({"issueFieldValue": chosen("O2", "In progress")});
    let fetched = read(of(vec![item(issue(1), &json!({"Status": value}))])).await;
    assert_eq!(status_of(&fetched, 0), ("project:O2", "In progress"));
}

#[tokio::test(start_paused = true)]
async fn without_a_status_field_the_issues_have_their_own() {
    let own = json!({"status": planning("S3", "In progress", "started", "OPEN")});
    let mut shop = of(vec![item(with(issue(1), &own), &json!({}))]);
    shop.fields = vec![field("F_title", "Title", "TITLE")];
    let fetched = read(shop).await;
    assert_eq!(status_of(&fetched, 0), ("S3", "In progress"));
    let columns = columns(&fetched);
    let names: Vec<_> = columns.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        ["Backlog", "Todo", "In progress", "In review", "Done"]
    );
    assert_eq!(columns[2].1, ["S3"]);
}

#[tokio::test(start_paused = true)]
async fn an_own_status_that_github_refuses_is_unknown() {
    let mut shop = of(vec![item(issue(1), &json!({}))]);
    shop.fields = Vec::new();
    shop.errors = vec![(
        "SERVICE_UNAVAILABLE",
        "repositoryOwner.projectV2.items.nodes.0.content.status",
    )];
    assert_eq!(status_of(&read(shop).await, 0), ("unread", "Unknown"));
}

/// The field became one of another kind.
#[tokio::test(start_paused = true)]
async fn a_value_of_another_kind_is_no_value() {
    let fetched = read(of(vec![item(issue(1), &json!({"Status": {}}))])).await;
    assert_eq!(status_of(&fetched, 0), ("project:no-status", "No status"));
}

#[tokio::test(start_paused = true)]
async fn a_backlog_column_stays_beside_the_sprints() {
    let now = iteration("now", "Sprint 8", 3);
    let mut shop = with_sprints(vec![in_sprint(issue(1), &now)]);
    shop.fields[1] = status(&[("O0", "Backlog"), ("O2", "In progress"), ("O3", "Done")]);
    let fetched = read(shop).await;
    let names: Vec<_> = columns(&fetched)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["Backlog", "In progress", "Done"]);
}

#[tokio::test(start_paused = true)]
async fn without_any_status_an_issue_is_open_or_closed() {
    let mut shop = of(vec![
        item(issue(1), &json!({})),
        item(closed(2, 5), &json!({})),
    ]);
    // A status without choices says nothing.
    shop.fields = vec![status(&[])];
    shop.statuses = None;
    let fetched = read(shop).await;
    assert_eq!(data(&fetched).board, BoardKind::Columns);
    assert_eq!(status_of(&fetched, 0), ("open", "Open"));
    assert_eq!(status_of(&fetched, 1), ("closed", "Closed"));
}

#[tokio::test(start_paused = true)]
async fn iterations_become_sprints() {
    let now = iteration("now", "Sprint 8", 3);
    let next = iteration("next", "Sprint 9", -11);
    let items = vec![
        in_sprint(issue(1), &now),
        in_sprint(issue(2), &next),
        in_sprint(issue(3), &iteration("old", "Sprint 7", 17)),
        todo(4),
        item(issue(5), &json!({})),
    ];
    let fetched = read(with_sprints(items)).await;
    let data = data(&fetched);
    assert_eq!(data.board, BoardKind::Sprints);
    let sprints: Vec<_> = data
        .sprints
        .iter()
        .map(|it| (&*it.name, it.active, it.ends))
        .collect();
    let ends = |days: i64| Some(today() + days.days());
    assert_eq!(
        sprints,
        [("Sprint 8", true, ends(10)), ("Sprint 9", false, ends(24))]
    );
    let of: Vec<_> = data.stories.iter().map(|story| story.sprint).collect();
    let (now, next) = (Some(data.sprints[0].id), Some(data.sprints[1].id));
    assert_eq!(of, [now, next, None, None, None]);
    // The backlog is a list of its own, so there is no column for it.
    let todo = vec![
        "project:O1",
        "project:no-status",
        "project:open",
        "project:unread",
    ];
    assert_eq!(columns(&fetched)[0], ("Todo", todo));
}

/// GitHub counts the days elsewhere, so it can be over there and not yet here.
#[tokio::test(start_paused = true)]
async fn an_iteration_that_only_an_issue_names_is_a_sprint_too() {
    let mut shop = of(vec![in_sprint(issue(1), &iteration("now", "Sprint 8", 13))]);
    shop.fields
        .push(sprints(&[iteration("next", "Sprint 9", -2)]));
    let fetched = read(shop).await;
    let names: Vec<_> = data(&fetched).sprints.iter().map(|it| &*it.name).collect();
    assert_eq!(names, ["Sprint 8", "Sprint 9"]);
}

/// The board would be empty otherwise.
#[tokio::test(start_paused = true)]
async fn iterations_that_nobody_ever_used_make_no_sprints() {
    let fetched = read(with_sprints(vec![todo(1), todo(2)])).await;
    assert_eq!(data(&fetched).board, BoardKind::BacklogColumn);
    assert!(data(&fetched).sprints.is_empty());
    let mut stories = data(&fetched).stories.iter();
    assert!(stories.all(|story| story.sprint.is_none()));
}

/// GitHub leaves the issues in the last one when it ends, and somebody has to put the first
/// one into the next.
#[tokio::test(start_paused = true)]
async fn a_new_iteration_is_a_sprint_before_it_has_an_issue() {
    let old = iteration("old", "Sprint 7", 17);
    let items = vec![todo(1), in_sprint(issue(2), &old)];
    let fetched = read(with_sprints(items)).await;
    assert_eq!(data(&fetched).board, BoardKind::Sprints);
    let names: Vec<_> = data(&fetched).sprints.iter().map(|it| &*it.name).collect();
    assert_eq!(names, ["Sprint 8", "Sprint 9"]);
    let mut stories = data(&fetched).stories.iter();
    assert!(stories.all(|story| story.sprint.is_none()));
}

/// Nobody plans with them any more.
#[tokio::test(start_paused = true)]
async fn a_project_whose_iterations_are_all_over_has_no_sprints() {
    let old = iteration("old", "Sprint 7", 17);
    let mut shop = of(vec![
        todo(1),
        in_sprint(issue(2), &old),
        in_sprint(closed(3, 5), &old),
    ]);
    shop.fields.push(sprints(&[]));
    let fetched = read(shop).await;
    assert_eq!(data(&fetched).board, BoardKind::BacklogColumn);
    assert!(data(&fetched).sprints.is_empty());
    assert_eq!(data(&fetched).stories.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn the_backlog_has_no_closed_issues() {
    let now = iteration("now", "Sprint 8", 3);
    let items = vec![
        in_sprint(issue(1), &now),
        in_sprint(closed(2, 5), &now),
        item(closed(3, 5), &json!({"Status": chosen("O3", "Done")})),
    ];
    let fetched = read(with_sprints(items)).await;
    assert_eq!(keys(&fetched), ["shop/pay#1", "shop/pay#2"]);
}

#[tokio::test(start_paused = true)]
async fn an_issue_leaves_the_board_two_weeks_after_it_was_closed() {
    let items = vec![
        item(closed(1, 13 * 24), &json!({})),
        item(closed(2, 15 * 24), &json!({})),
    ];
    let fetched = read(of(items)).await;
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    assert_eq!(status_of(&fetched, 0), ("project:closed", "Closed"));
}

#[tokio::test(start_paused = true)]
async fn an_estimate_can_have_several_names() {
    let values =
        json!({"Points": {"number": 1.0}, "story points": {"issueFieldValue": {"value": 8.0}}});
    for names in [["Points", "story points"], ["story points", "Points"]] {
        let mut shop = of(vec![item(issue(1), &values)]);
        shop.fields
            .extend(names.map(|name| field(name, name, "NUMBER")));
        shop.fields.push(field("F_text", "Estimate", "TEXT"));
        let fetched = read(shop).await;
        assert_eq!(data(&fetched).stories[0].points, Some(8.0));
    }
}

#[tokio::test(start_paused = true)]
async fn items_that_cannot_be_shown_are_counted() {
    let items = vec![
        todo(1),
        other("REDACTED", &Value::Null),
        other("ISSUE", &Value::Null),
        other("DRAFT_ISSUE", &json!({"__typename": "DraftIssue"})),
        other("PULL_REQUEST", &json!({"__typename": "PullRequest"})),
    ];
    let fetched = read(of(items)).await;
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    assert_eq!(
        fetched.problems,
        [
            "shop/7 has 2 items that your login may not see, so they aren't shown.",
            "shop/7 has a draft, which isn't shown. Turn it into an issue on GitHub to see it here.",
        ]
    );
    assert_eq!(fetched.cut, [Part::Stories(None)]);
}

#[tokio::test(start_paused = true)]
async fn drafts_alone_leave_the_lists_whole() {
    let draft = other("DRAFT_ISSUE", &json!({"__typename": "DraftIssue"}));
    let fetched = read(of(vec![draft.clone(), draft])).await;
    assert!(fetched.cut.is_empty());
    assert!(
        fetched.problems[0].starts_with("shop/7 has 2 drafts,"),
        "{:?}",
        fetched.problems
    );
}

#[tokio::test(start_paused = true)]
async fn a_status_that_github_refuses_is_unknown() {
    let mut shop = with_sprints(vec![
        in_sprint(issue(1), &iteration("now", "Sprint 8", 3)),
        item(issue(2), &json!({"Status": null})),
        Value::Null,
    ]);
    shop.errors = vec![(
        "SERVICE_UNAVAILABLE",
        "repositoryOwner.projectV2.items.nodes.1.status",
    )];
    let fetched = read(shop).await;
    assert_eq!(status_of(&fetched, 1), ("project:unread", "Unknown"));
    let expected = "shop/7: GitHub left out something, so issues or parts of them can be \
                    missing. Something is SERVICE_UNAVAILABLE";
    assert_eq!(fetched.problems.len(), 1);
    assert!(
        fetched.problems[0].starts_with(expected),
        "{:?}",
        fetched.problems
    );
    // Both lists of the board: the backlog and the sprints.
    assert_eq!(fetched.cut.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn an_item_that_fails_is_not_called_hidden() {
    let mut shop = of(vec![todo(1), other("ISSUE", &Value::Null)]);
    shop.errors = vec![(
        "SERVICE_UNAVAILABLE",
        "repositoryOwner.projectV2.items.nodes.1.content",
    )];
    let fetched = read(shop).await;
    assert_eq!(fetched.problems.len(), 1, "{:?}", fetched.problems);
    assert!(fetched.problems[0].contains("GitHub left out something"));
}

#[tokio::test(start_paused = true)]
async fn an_item_that_is_left_out_is_named() {
    let fetched = read(of(vec![todo(1), Value::Null])).await;
    assert_eq!(fetched.cut, [Part::Stories(None)]);
    assert!(fetched.problems[0].ends_with("Open the Project on GitHub to see all of it."));
}

#[tokio::test(start_paused = true)]
async fn labels_and_assignees_that_are_left_out_are_missed() {
    for part in [
        json!({"labels": null}),
        json!({"labels": {"nodes": [null, {"name": "tax"}]}}),
        json!({"assignedActors": {"nodes": [null, user(103, "noa")]}}),
    ] {
        let one = item(with(issue(1), &part), &json!({}));
        let fetched = read(of(vec![one])).await;
        assert_eq!(keys(&fetched), ["shop/pay#1"], "{part}");
        assert_eq!(fetched.cut, [Part::Stories(None)], "{part}");
        assert!(fetched.problems[0].contains("GitHub left out something"));
    }
}

#[tokio::test(start_paused = true)]
async fn an_issue_stays_without_its_refused_labels_or_milestone() {
    for (part, path) in [
        (
            "labels",
            "repositoryOwner.projectV2.items.nodes.0.content.labels",
        ),
        (
            "milestone",
            "repositoryOwner.projectV2.items.nodes.0.content.milestone",
        ),
    ] {
        let one = item(with(issue(1), &json!({part: null})), &json!({}));
        let mut shop = of(vec![one]);
        shop.errors = vec![("FORBIDDEN", path)];
        let fetched = read(shop).await;
        assert_eq!(keys(&fetched), ["shop/pay#1"], "{part}");
        assert_eq!(fetched.cut, [Part::Stories(None)], "{part}");
        assert!(fetched.problems[0].contains("Something is FORBIDDEN"));
    }
}

#[tokio::test(start_paused = true)]
async fn a_long_project_is_cut() {
    let fetched = read(of((1..=1001).map(todo).collect())).await;
    assert_eq!(data(&fetched).stories.len(), 1000);
    assert_eq!(fetched.cut, [Part::Stories(None)]);
    assert!(
        fetched.problems[0].contains("more than 1000 items"),
        "{:?}",
        fetched.problems
    );
    let whole = read(of((1..=1000).map(todo).collect())).await;
    assert!(whole.cut.is_empty() && whole.problems.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_cursor_that_stays_the_same_ends_the_list() {
    let mut shop = of(vec![todo(1)]);
    shop.cursor = Some("0");
    let world = World::new(shop).await;
    let fetched = world.all().await;
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    assert_eq!(fetched.cut, [Part::Stories(None)]);
    assert_eq!(world.asked().len(), 3);
}

/// It got another place between two pages.
#[tokio::test(start_paused = true)]
async fn an_issue_that_comes_twice_is_shown_once() {
    let newer = item(issue(1), &json!({"Status": chosen("O2", "In progress")}));
    let fetched = read(of(vec![todo(1), todo(2), newer])).await;
    assert_eq!(keys(&fetched), ["shop/pay#2", "shop/pay#1"]);
    assert_eq!(status_of(&fetched, 1), ("project:O2", "In progress"));
}

/// All cards would lose their status, as if nobody had begun.
#[tokio::test(start_paused = true)]
async fn a_field_that_changes_meanwhile_changes_no_story() {
    let mut shop = with_sprints(vec![in_sprint(issue(1), &iteration("now", "Sprint 8", 3))]);
    shop.fields.push(field("F_estimate", "Estimate", "NUMBER"));
    let world = World::new(shop).await;
    let before = world.all().await;
    for key in ["status", "sprint", "estimate"] {
        for new in [Value::Null, json!({"id": "F_other"}), json!({})] {
            world.edit(|shop| {
                shop.new_ids = HashMap::from([(key, new)]);
                shop.items[0]["values"] = json!({});
            });
            advance(Duration::from_secs(61)).await;
            let fetched = world.all().await;
            assert_eq!(fetched.data, before.data, "{key}");
            assert!(fetched.problems[0].contains("The fields of the Project changed"));
            assert!(fetched.problems[0].contains("shown as they were at"));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn fields_that_are_missing_are_not_taken_for_a_project_without_them() {
    let mut shop = of(vec![todo(1)]);
    shop.fields.push(Value::Null);
    let error = World::new(shop).await.error().await;
    assert_eq!(error, "GitHub didn't give all fields of the Project.");
    let mut shop = of(vec![todo(1)]);
    shop.field_errors = vec![(
        "SERVICE_UNAVAILABLE",
        "repositoryOwner.projectV2.fields.nodes.1",
    )];
    let error = World::new(shop).await.error().await;
    let expected = "GitHub didn't give all fields of the Project. Something is SERVICE_UNAVAILABLE";
    assert_eq!(error, expected);
}

#[tokio::test(start_paused = true)]
async fn statuses_that_are_missing_only_matter_without_a_status_field() {
    let mut shop = of(vec![todo(1)]);
    shop.statuses = None;
    shop.field_errors = vec![("SERVICE_UNAVAILABLE", "repositoryOwner.planningStatuses")];
    let world = World::new(shop).await;
    assert_eq!(status_of(&world.all().await, 0), ("project:O1", "Todo"));
    world.edit(|shop| shop.fields = Vec::new());
    advance(Duration::from_secs(61)).await;
    let fetched = world.all().await;
    assert_eq!(status_of(&fetched, 0), ("project:O1", "Todo"));
    assert!(fetched.problems[0].contains("SERVICE_UNAVAILABLE"));
    world.edit(|shop| {
        shop.field_errors = Vec::new();
        shop.statuses = Some(vec![all_statuses().swap_remove(0), Value::Null]);
    });
    advance(Duration::from_secs(61)).await;
    let fetched = world.all().await;
    assert_eq!(status_of(&fetched, 0), ("project:O1", "Todo"));
    assert!(fetched.problems[0].contains("didn't give all fields"));
}

/// Of a company that wants a login of its own. The Project is there all the same.
#[tokio::test(start_paused = true)]
async fn items_that_a_company_hides_leave_the_rest() {
    let world = World::new(of(vec![todo(1)])).await;
    let shop = world.shop.clone();
    let reply = shop.lock().expect("lock").fields();
    let hidden = reply.header("X-GitHub-SSO", "partial-results; organizations=21955855");
    let page = json!({"first": 50, "hasStatus": true, "status": "Status"});
    let items = shop.lock().expect("lock").items(&page);
    let hidden_items = items.header("X-GitHub-SSO", "partial-results; organizations=21955855");
    world.edit(|shop| {
        shop.broken_fields = Some(hidden);
        shop.broken_items = Some(hidden_items);
    });
    let fetched = world.all().await;
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    assert_eq!(fetched.cut, [Part::Stories(None)]);
    assert!(fetched.problems[0].contains("GitHub left out something"));
}

fn lacks_scope() -> Reply {
    let message = "Your token has not been granted the required scopes to execute this query. \
                   The 'projectV2' field requires one of the following scopes: ['read:project'].";
    let error = json!({"type": "INSUFFICIENT_SCOPES", "message": message});
    Reply::json(
        200,
        &json!({"data": {"repositoryOwner": null}, "errors": [error]}),
    )
}

#[tokio::test(start_paused = true)]
async fn without_the_right_the_board_has_the_issues_of_the_repos() {
    let world = World::new(of(vec![todo(1)])).await;
    world.edit(|shop| shop.broken = Some(lacks_scope()));
    let fetched = world.all().await;
    assert_eq!(keys(&fetched), ["shop/pay#99"]);
    assert_eq!(
        fetched.problems,
        [
            "shop/7: GitHub doesn't let your login do this: it has no right to read Projects. Run \
             `gh auth refresh -s project`, or give your token that right. Until that works, the \
             board shows the issues of your repos."
        ]
    );
    assert!(world.next().await.data.is_none());
    world.edit(|shop| shop.broken = None);
    world.issues.try_login_again();
    assert_eq!(keys(&world.next().await), ["shop/pay#1"]);
    // Also without the caller asking for everything, the other board is news.
    world.edit(|shop| shop.broken = Some(lacks_scope()));
    world.issues.try_login_again();
    assert_eq!(keys(&world.next().await), ["shop/pay#99"]);
}

#[tokio::test(start_paused = true)]
async fn without_the_right_and_without_repos_there_is_an_error() {
    let mut shop = of(vec![todo(1)]);
    shop.broken = Some(lacks_scope());
    let world = World::with(shop, "shop/7", Vec::new()).await;
    assert!(world.error().await.contains("gh auth refresh -s project"));
}

#[tokio::test(start_paused = true)]
async fn a_project_that_is_not_there_is_named() {
    let nothing = json!({"repositoryOwner": {"__typename": "User", "projectV2": null}});
    for owner in [nothing, json!({"repositoryOwner": null})] {
        let mut shop = of(Vec::new());
        shop.broken = Some(Reply::graph(&owner, &[]));
        let fetched = read(shop).await;
        assert_eq!(keys(&fetched), ["shop/pay#99"]);
        let expected = "shop/7: Not found, or your login may not see it.";
        assert!(
            fetched.problems[0].starts_with(expected),
            "{:?}",
            fetched.problems
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_check_of_a_project_asks_only_for_its_fields() {
    let world = World::new(Shop::default()).await;
    assert_eq!(world.issues.check_project().await, Ok(()));
    assert_eq!(world.asked(), ["ProjectFields"]);

    let (fake, client) = start(Data::default().person("ghp_made-up-by-alex", 101, "alex")).await;
    let without = Issues::new(client, vec!["shop/pay".into()]);
    assert_eq!(without.check_project().await, Ok(()));
    assert_eq!(questions(&fake).len(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_check_says_why_a_project_can_not_be_read() {
    let world = World::new(Shop::default()).await;
    world.edit(|shop| shop.broken = Some(lacks_scope()));
    let error = world.issues.check_project().await.expect_err("no right");
    assert!(error.to_string().contains("gh auth refresh -s project"));

    let nothing = json!({"repositoryOwner": null});
    world.edit(|shop| shop.broken = Some(Reply::graph(&nothing, &[])));
    let error = world.issues.check_project().await;
    assert_eq!(error, Err(Failed::NotFound));
}

#[tokio::test(start_paused = true)]
async fn a_project_without_a_proper_address_is_not_asked_for() {
    for name in ["shop", "shop/", "/7", "shop/0", "shop/x", "shop/7/8"] {
        let world = World::with(Shop::default(), name, vec!["shop/pay".into()]).await;
        let error = world.error().await;
        assert!(error.contains("as owner and number"), "{error}");
        assert_eq!(world.asked().len(), 0, "{name}");
    }
}

/// The board would show other issues, and a minute later these again.
#[tokio::test(start_paused = true)]
async fn an_error_that_passes_never_brings_the_repos() {
    let broken = Reply::json(500, &json!({"message": "Something broke"}));
    let mut shop = of(vec![todo(1)]);
    shop.broken_items = Some(broken.clone());
    let world = World::new(shop).await;
    world.error().await;
    assert!(!world.asked().contains(&"Issues".into()));
    world.edit(|shop| shop.broken_items = None);
    advance(Duration::from_secs(61)).await;
    let before = world.all().await;
    world.edit(|shop| shop.broken_items = Some(broken));
    advance(Duration::from_secs(61)).await;
    let after = world.all().await;
    assert_eq!(after.data, before.data);
    assert!(
        after.problems[0].contains("shown as they were at"),
        "{:?}",
        after.problems
    );
}

#[tokio::test(start_paused = true)]
async fn a_project_is_read_once_a_minute() {
    let world = World::new(of(vec![todo(1)])).await;
    world.all().await;
    assert_eq!(world.asked(), ["ProjectFields", "ProjectItems"]);
    advance(Duration::from_secs(59)).await;
    assert!(world.next().await.data.is_none());
    assert_eq!(world.asked().len(), 2);
    advance(Duration::from_secs(2)).await;
    world.next().await;
    assert_eq!(world.asked().len(), 4);
}

#[tokio::test(start_paused = true)]
async fn many_pages_are_read_less_often() {
    let world = World::new(of((1..=901).map(todo).collect())).await;
    world.all().await;
    // One for the fields, and 19 for the items.
    assert_eq!(world.asked().len(), 20);
    advance(Duration::from_secs(75)).await;
    world.next().await;
    assert_eq!(world.asked().len(), 20);
    advance(Duration::from_secs(10)).await;
    world.next().await;
    assert_eq!(world.asked().len(), 40);
}

#[tokio::test(start_paused = true)]
async fn after_a_change_the_project_is_read_at_once() {
    let world = World::new(of(vec![todo(1)])).await;
    world.all().await;
    let ask = Ask {
        changed: vec![IssueId("I_1".into())],
        ..Ask::default()
    };
    let broken = Reply::json(500, &json!({"message": "Something broke"}));
    world.edit(|shop| shop.broken_items = Some(broken));
    let fetched = world.issues.fetch(&ask).await.expect("the old ones");
    // They may lack the change.
    assert_eq!(fetched.missing, [Part::Stories(None)]);
    world.edit(|shop| {
        shop.broken_items = None;
        shop.items = vec![todo(1), todo(2)];
    });
    let fetched = world.issues.fetch(&ask).await.expect("the new ones");
    assert_eq!(keys(&fetched), ["shop/pay#1", "shop/pay#2"]);
    assert!(fetched.missing.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_slow_project_ends_after_two_minutes() {
    let mut shop = of((1..=1000).map(todo).collect());
    shop.takes = Duration::from_secs(9);
    let world = World::new(shop).await;
    let started = tokio::time::Instant::now();
    world.all().await;
    assert!(
        started.elapsed() < Duration::from_secs(125),
        "{:?}",
        started.elapsed()
    );
    // It isn't asked again right away.
    let asked = world.asked().len();
    world.next().await;
    assert_eq!(world.asked().len(), asked);
}

#[tokio::test(start_paused = true)]
async fn a_login_that_ended_is_the_error_of_everything() {
    let world = World::new(of(vec![todo(1)])).await;
    world.all().await;
    let refused = Reply::json(401, &json!({"message": "Bad credentials"}));
    world.edit(|shop| shop.broken = Some(refused));
    advance(Duration::from_secs(61)).await;
    let fetched = world.issues.fetch(&Ask::everything()).await;
    assert!(
        matches!(fetched, Err(PortError::Login { .. })),
        "{fetched:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn what_github_allows_stays_for_the_user_when_it_is_nearly_used_up() {
    let mut shop = of(vec![todo(1)]);
    shop.fields.push(field("F_estimate", "Estimate", "NUMBER"));
    let world = World::new(shop).await;
    let page = world
        .shop
        .lock()
        .expect("lock")
        .items(&json!({"first": 50, "hasStatus": true,
        "status": "Status", "hasEstimate": true, "estimate": "Estimate"}));
    world.edit(|shop| shop.broken_items = Some(page.left("graphql", 400, 3000)));
    world.all().await;
    advance(Duration::from_secs(600)).await;
    let asked = world.asked().len();
    let fetched = world.all().await;
    assert_eq!(world.asked().len(), asked);
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    assert!(fetched.problems[0].starts_with("Most of what GitHub allows"));
    world.issues.try_login_again();
    let fetched = world.all().await;
    assert_eq!(world.asked().len(), asked + 2);
    assert!(fetched.problems.is_empty(), "{:?}", fetched.problems);
}

#[tokio::test(start_paused = true)]
async fn the_first_look_also_waits_when_the_limit_is_nearly_used_up() {
    let world = World::new(of(vec![todo(1)])).await;
    let fields = world.shop.lock().expect("lock").fields();
    let pause = Reply::says(403, "You have exceeded a secondary rate limit");
    world.edit(|shop| {
        shop.broken_fields = Some(fields.left("graphql", 100, 3000));
        shop.broken_items = Some(pause.header("Retry-After", "60"));
    });
    world.error().await;
    world.edit(|shop| shop.broken_items = None);
    advance(Duration::from_secs(300)).await;
    let asked = world.asked().len();
    assert_eq!(world.error().await, NEARLY_USED_UP);
    assert_eq!(world.asked().len(), asked);
}

#[tokio::test(start_paused = true)]
async fn github_without_the_preview_still_gives_the_project() {
    let world = World::new(of(vec![todo(1)])).await;
    let message = "Field 'planningStatuses' doesn't exist on type 'Organization'";
    let error = json!({"message": message, "extensions": {"code": "undefinedField"}});
    let unknown = Reply::json(200, &json!({"errors": [error]}));
    world.edit(|shop| shop.broken = Some(unknown));
    let shop = world.shop.clone();
    // The second question comes without the preview.
    let fetching = async {
        tokio::task::yield_now().await;
        while world.asked().is_empty() {
            tokio::task::yield_now().await;
        }
        shop.lock().expect("lock").broken = None;
    };
    let (fetched, ()) = tokio::join!(world.all(), fetching);
    assert_eq!(keys(&fetched), ["shop/pay#1"]);
    let last = questions(&world.fake).pop().expect("a question");
    assert!(!last.json()["query"].to_string().contains("category"));
}

mod days {
    use jiff::civil::date;

    use super::*;

    fn sprint(duration: i64, today: Date) -> Option<Sprint> {
        let value = json!({"id": "a1b2c3d4", "title": "One\u{202e}", "startDate": "2027-01-04",
            "duration": duration});
        let iteration: Iteration = serde_json::from_value(value).expect("an iteration");
        iteration.sprint(today)
    }

    #[test]
    fn a_sprint_runs_from_its_first_to_its_last_day() {
        let is_active = |day| sprint(14, date(2027, 1, day)).map(|sprint| sprint.active);
        assert_eq!(
            [3, 4, 17, 18].map(is_active),
            [Some(false), Some(true), Some(true), None]
        );
        let one = sprint(14, date(2027, 1, 4)).expect("a sprint");
        assert_eq!(one.ends, Some(date(2027, 1, 17)));
        assert_eq!(one.name, "One");
    }

    #[test]
    fn a_strange_duration_is_no_problem() {
        for duration in [i64::MIN, 0, 1] {
            let one = sprint(duration, date(2027, 1, 4)).expect("a sprint");
            assert_eq!(one.ends, Some(date(2027, 1, 4)));
        }
        assert!(sprint(i64::MAX, date(2027, 1, 4)).is_some());
    }

    /// The engine keeps the number in its database, so it may never change.
    #[test]
    fn a_sprint_always_has_the_same_number() {
        let one = sprint(14, date(2027, 1, 4)).expect("a sprint");
        assert_eq!(one.id, 4_532_767_745_974_273_794);
        assert!(i64::try_from(one.id).is_ok());
    }
}

mod oddities {
    //! What an answer can have or lack without being an error.

    use super::*;

    fn now() -> Value {
        iteration("now", "Sprint 8", 3)
    }

    fn sprint_names(fetched: &Fetched) -> Vec<&str> {
        let sprints = &data(fetched).sprints;
        sprints.iter().map(|sprint| &*sprint.name).collect()
    }

    /// The story would go to the backlog, and the board could lose its sprints.
    #[tokio::test(start_paused = true)]
    async fn a_sprint_that_github_refuses_leaves_the_old_board() {
        let items = vec![in_sprint(issue(1), &now()), todo(2)];
        let world = World::new(with_sprints(items)).await;
        let before = world.all().await;
        let lose = |shop: &mut Shop| {
            shop.items[0]["values"]["Iteration"] = Value::Null;
            shop.errors = vec![(
                "RESOURCE_LIMITS_EXCEEDED",
                "repositoryOwner.projectV2.items.nodes.0.sprint",
            )];
        };
        world.edit(lose);
        advance(Duration::from_secs(61)).await;
        let fetched = world.all().await;
        assert_eq!(fetched.data, before.data);
        let expected = "shop/7: GitHub didn't give all sprints of the Project. Something is \
                        RESOURCE_LIMITS_EXCEEDED. Its issues are shown as they were at";
        assert!(
            fetched.problems[0].starts_with(expected),
            "{:?}",
            fetched.problems
        );
    }

    /// Something is better than nothing, also the second time.
    #[tokio::test(start_paused = true)]
    async fn without_an_old_board_refused_sprints_are_only_named() {
        let mut shop = with_sprints(vec![in_sprint(issue(1), &now()), todo(2)]);
        shop.errors = vec![(
            "FORBIDDEN",
            "repositoryOwner.projectV2.items.nodes.1.sprint",
        )];
        let world = World::new(shop).await;
        let fetched = world.all().await;
        assert_eq!(keys(&fetched), ["shop/pay#1", "shop/pay#2"]);
        assert!(fetched.problems[0].contains("Something is FORBIDDEN"));
        world.edit(|shop| shop.items.push(todo(3)));
        advance(Duration::from_secs(61)).await;
        assert_eq!(keys(&world.all().await).len(), 3);
        // A whole one takes its place.
        world.edit(|shop| shop.errors = Vec::new());
        advance(Duration::from_secs(61)).await;
        assert!(world.all().await.problems.is_empty());
    }

    /// Such an error can be about anything, but not about sprints that aren't there.
    #[tokio::test(start_paused = true)]
    async fn an_error_says_nothing_about_sprints_if_there_are_none() {
        for path in ["", "repositoryOwner.projectV2.items"] {
            let world = World::new(of(vec![todo(1)])).await;
            world.all().await;
            world.edit(|shop| {
                shop.items.push(todo(2));
                shop.errors = vec![("SERVICE_UNAVAILABLE", path)];
            });
            advance(Duration::from_secs(61)).await;
            let fetched = world.all().await;
            assert_eq!(keys(&fetched), ["shop/pay#1", "shop/pay#2"], "{path}");
            assert_eq!(fetched.problems.len(), 1, "{:?}", fetched.problems);
            assert!(fetched.problems[0].contains("left out something"));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_sprint_of_an_unknown_form_is_named_without_an_old_board() {
        let values = json!({"Iteration": {"iterationId": 5}});
        let fetched = read_strange(with_sprints(vec![item(issue(1), &values)])).await;
        assert_eq!(fetched.cut, [Part::Stories(None)]);
        assert!(fetched.problems[0].contains("left out something"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_status_without_an_id_is_found_by_its_name() {
        let named = |name: &str| json!({"Status": {"optionId": null, "name": name}});
        let items = vec![
            item(issue(1), &named("Done")),
            item(issue(2), &named("Review")),
            item(issue(3), &named("Gone")),
        ];
        let mut shop = of(items);
        shop.fields = vec![status(&[
            ("O1", "Review"),
            ("O2", "Review"),
            ("O3", "Done"),
        ])];
        let fetched = read(shop).await;
        assert_eq!(status_of(&fetched, 0), ("project:O3", "Done"));
        assert_eq!(status_of(&fetched, 1), ("project:unread", "Unknown"));
        assert_eq!(status_of(&fetched, 2), ("project:unread", "Unknown"));
        assert_eq!(fetched.cut, [Part::Stories(None)]);
    }

    /// An empty board would take the place of the one that the engine has saved.
    #[tokio::test(start_paused = true)]
    async fn a_time_that_ends_before_the_first_page_is_an_error() {
        let world = World::new(of(vec![todo(1)])).await;
        let reader = world.issues.reader();
        let ends = tokio::time::Instant::now();
        let project = Project {
            on: &reader,
            preview: &world.issues.preview,
            name: "shop/7",
        };
        let on = reader.until(ends);
        let fields = Fields::default();
        let mut pages = 0;
        let read = project.items((&on, ends), ("shop", 7), &fields, &mut pages);
        assert!(read.await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_sprint_of_an_unknown_form_leaves_the_old_board() {
        let world = World::new(with_sprints(vec![in_sprint(issue(1), &now())])).await;
        let before = world.all().await;
        world.fake.edit(|github| github.is_strange = true);
        world.edit(|shop| shop.items[0]["values"]["Iteration"] = json!({"iterationId": 5}));
        advance(Duration::from_secs(61)).await;
        assert_eq!(world.all().await.data, before.data);
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_value_is_no_value() {
        let mut shop = of(vec![item(
            issue(1),
            &json!({"Status": {"optionId": null, "name": null}, "Estimate": {"number": null}}),
        )]);
        shop.fields.push(field("F_estimate", "Estimate", "NUMBER"));
        let fetched = read(shop).await;
        assert_eq!(status_of(&fetched, 0), ("project:no-status", "No status"));
        assert_eq!(data(&fetched).stories[0].points, None);
        assert!(fetched.problems.is_empty(), "{:?}", fetched.problems);
    }

    #[tokio::test(start_paused = true)]
    async fn a_status_without_a_name_has_the_one_of_the_field() {
        let nameless = |id: &str| json!({"Status": {"optionId": id, "name": null}});
        let items = vec![
            item(issue(1), &nameless("O2")),
            item(issue(2), &nameless("O9")),
        ];
        let fetched = read(of(items)).await;
        assert_eq!(status_of(&fetched, 0), ("project:O2", "In progress"));
        assert_eq!(status_of(&fetched, 1), ("project:unread", "Unknown"));
        assert_eq!(fetched.cut, [Part::Stories(None)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_value_of_an_unknown_form_is_a_gap() {
        let mut shop = of(vec![
            item(issue(1), &json!({"Status": {"optionId": 5}})),
            item(
                issue(2),
                &json!({"Status": chosen("O1", "Todo"), "Estimate": {"number": "many"}}),
            ),
        ]);
        shop.fields.push(field("F_estimate", "Estimate", "NUMBER"));
        let fetched = read_strange(shop).await;
        assert_eq!(status_of(&fetched, 0), ("project:unread", "Unknown"));
        assert_eq!(status_of(&fetched, 1), ("project:O1", "Todo"));
        assert_eq!(fetched.cut, [Part::Stories(None)]);
        let mut shop = of(vec![item(
            issue(2),
            &json!({"Estimate": {"number": "many"}}),
        )]);
        shop.fields.push(field("F_estimate", "Estimate", "NUMBER"));
        assert_eq!(read_strange(shop).await.cut, [Part::Stories(None)]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_sprint_stays_when_its_last_issue_is_closed() {
        let items = vec![in_sprint(closed(1, 5), &now()), todo(2)];
        let fetched = read(with_sprints(items)).await;
        assert_eq!(data(&fetched).board, BoardKind::Sprints);
        assert_eq!(sprint_names(&fetched), ["Sprint 8", "Sprint 9"]);
        assert_eq!(keys(&fetched), ["shop/pay#1", "shop/pay#2"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_sprint_keeps_all_that_was_done_in_it() {
        let long = with(iteration("now", "Sprint 8", 20), &json!({"duration": 28}));
        let mut shop = of(vec![
            in_sprint(closed(1, 16 * 24), &long),
            item(closed(2, 16 * 24), &json!({})),
        ]);
        shop.fields.push(sprints(std::slice::from_ref(&long)));
        assert_eq!(keys(&read(shop).await), ["shop/pay#1"]);
    }

    /// The last one goes to the top after the first page.
    #[tokio::test(start_paused = true)]
    async fn an_issue_that_moves_up_meanwhile_is_missed() {
        let mut shop = of((1..=60).map(todo).collect());
        shop.then = Some(|shop| {
            let moved = shop.items.remove(54);
            shop.items.insert(0, moved);
        });
        let fetched = read(shop).await;
        assert!(!keys(&fetched).contains(&"shop/pay#55"));
        assert_eq!(fetched.cut, [Part::Stories(None)]);
        assert!(
            fetched.problems[0].contains("changed the order"),
            "{:?}",
            fetched.problems
        );
    }

    /// Other items came or went, but none is missing.
    #[tokio::test(start_paused = true)]
    async fn an_order_that_only_lost_or_got_an_item_is_whole() {
        for then in [
            (|shop| shop.items.push(todo(99))) as fn(&mut Shop),
            |shop| {
                shop.items.pop();
            },
        ] {
            let mut shop = of((1..=60).map(todo).collect());
            shop.then = Some(then);
            let fetched = read(shop).await;
            assert!(fetched.problems.is_empty(), "{:?}", fetched.problems);
        }
        let mut items: Vec<_> = (1..=60).map(todo).collect();
        items[3] = Value::Null;
        let fetched = read(of(items)).await;
        assert!(!fetched.problems[0].contains("changed the order"));
        // On a single page nothing can move.
        let mut shop = of(vec![todo(1)]);
        shop.total = Some(2);
        assert!(read(shop).await.problems.is_empty());
    }

    /// Only the end of the time makes a part of a Project worth showing.
    #[tokio::test(start_paused = true)]
    async fn an_error_on_a_later_page_is_an_error() {
        let mut shop = of((1..=60).map(todo).collect());
        shop.then = Some(|shop| {
            shop.broken_items = Some(Reply::json(500, &json!({"message": "Something broke"})));
        });
        World::new(shop).await.error().await;
    }

    #[tokio::test(start_paused = true)]
    async fn empty_pages_without_an_end_are_not_followed() {
        let mut shop = of(Vec::new());
        shop.is_endless = true;
        let world = World::new(shop).await;
        assert_eq!(world.all().await.cut, [Part::Stories(None)]);
        assert_eq!(world.asked().len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_project_shows_what_came_in_time() {
        let mut shop = of((1..=1000).map(todo).collect());
        shop.takes = Duration::from_secs(7);
        let world = World::new(shop).await;
        let fetched = world.all().await;
        let count = keys(&fetched).len();
        assert!((700..1000).contains(&count), "{count}");
        assert_eq!(fetched.cut, [Part::Stories(None)]);
        assert_eq!(
            fetched.problems,
            [
                "shop/7: GitHub took too long for all its issues. The board has only what came until \
              then."
            ]
        );
        // One that is whole stays.
        world.edit(|shop| shop.takes = Duration::ZERO);
        advance(Duration::from_secs(200)).await;
        assert_eq!(keys(&world.all().await).len(), 1000);
        world.edit(|shop| shop.takes = Duration::from_secs(7));
        advance(Duration::from_secs(200)).await;
        let fetched = world.all().await;
        assert_eq!(keys(&fetched).len(), 1000);
        let problem = &fetched.problems[0];
        assert!(problem.contains("shown as they were at"), "{problem}");
        assert!(!problem.contains("Try again"), "{problem}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_choice_never_comes_before_the_backlog() {
        let mut shop = of(vec![item(
            issue(1),
            &json!({"Status": chosen("O9", "Test")}),
        )]);
        shop.fields = vec![status(&[("O0", "Backlog")])];
        let fetched = read(shop).await;
        let backlog = vec![
            "project:O0",
            "project:no-status",
            "project:open",
            "project:unread",
        ];
        assert_eq!(columns(&fetched)[0], ("Backlog", backlog));
        assert_eq!(columns(&fetched)[1].0, "Test");
    }

    #[tokio::test(start_paused = true)]
    async fn the_iterations_called_sprint_count() {
        let quarter = with(
            field("F_quarter", "Quarter", "ITERATION"),
            &json!({"configuration": {"iterations": [iteration("q", "Q4", 3)]}}),
        );
        let sprint = with(
            field("F_sprint", " Sprint ", "ITERATION"),
            &json!({"configuration": {"iterations": [now()]}}),
        );
        let other = with(
            field("F_half", "Half", "ITERATION"),
            &json!({"configuration": {"iterations": [iteration("h", "H2", 3)]}}),
        );
        let values = json!({" Sprint ": within(&now()), "Quarter": within(&iteration("q", "Q4", 3)),
            "Half": within(&iteration("h", "H2", 3))});
        for (fields, expected) in [
            (vec![quarter.clone(), sprint.clone()], "Sprint 8"),
            (vec![sprint, quarter.clone()], "Sprint 8"),
            (vec![quarter, other], "Q4"),
        ] {
            let mut shop = of(vec![item(issue(1), &values)]);
            shop.fields.extend(fields);
            assert_eq!(sprint_names(&read(shop).await)[0], expected);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn sprints_without_a_status_field_keep_all_columns() {
        let mut shop = with_sprints(vec![in_sprint(issue(1), &now())]);
        shop.fields.remove(1);
        let fetched = read(shop).await;
        assert_eq!(data(&fetched).board, BoardKind::Sprints);
        let names: Vec<_> = columns(&fetched).iter().map(|(name, _)| *name).collect();
        assert_eq!(names[..2], ["Backlog", "Todo"]);
    }

    /// Each owner has statuses of their own, or none.
    #[tokio::test(start_paused = true)]
    async fn an_issue_of_another_owner_has_a_column_for_its_status() {
        let own = json!({"status": planning("X3", "Testing", "started", "OPEN")});
        for statuses in [Some(all_statuses()), None] {
            let mut shop = of(vec![item(with(issue(1), &own), &json!({}))]);
            shop.fields = Vec::new();
            shop.statuses = statuses;
            let fetched = read(shop).await;
            let columns = columns(&fetched);
            assert!(columns.contains(&("Testing", vec!["X3"])), "{columns:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_status_is_unknown_also_without_the_preview() {
        let mut shop = of(vec![item(issue(1), &json!({}))]);
        shop.fields = Vec::new();
        shop.statuses = None;
        shop.errors = vec![(
            "FORBIDDEN",
            "repositoryOwner.projectV2.items.nodes.0.content.status",
        )];
        assert_eq!(status_of(&read(shop).await, 0), ("unread", "Unknown"));
    }

    #[tokio::test(start_paused = true)]
    async fn an_error_is_only_about_its_own_item() {
        let mut shop = of((1..=11)
            .map(|number| item(issue(number), &json!({})))
            .collect());
        shop.errors = vec![(
            "FORBIDDEN",
            "repositoryOwner.projectV2.items.nodes.10.status",
        )];
        let fetched = read(shop).await;
        assert_eq!(status_of(&fetched, 1), ("project:no-status", "No status"));
        assert_eq!(status_of(&fetched, 10), ("project:unread", "Unknown"));
        // The beginning of a path is no place either.
        let mut items: Vec<_> = (1..=11)
            .map(|number| item(issue(number), &json!({})))
            .collect();
        items[1] = Value::Null;
        let mut shop = of(items);
        shop.errors = vec![("FORBIDDEN", "repositoryOwner.projectV2.items.nodes.1")];
        let fetched = read(shop).await;
        assert_eq!(status_of(&fetched, 9), ("project:no-status", "No status"));
    }

    /// Of a company that wants a login of its own. It hides items, not values.
    #[tokio::test(start_paused = true)]
    async fn hidden_items_say_nothing_about_a_status() {
        let world = World::new(of(vec![item(issue(1), &json!({}))])).await;
        let page = json!({"first": 50, "hasStatus": true, "status": "Status"});
        let page = world.shop.lock().expect("lock").items(&page);
        let page = page.header("X-GitHub-SSO", "partial-results; organizations=21955855");
        world.edit(|shop| shop.broken_items = Some(page));
        let fetched = world.all().await;
        assert_eq!(status_of(&fetched, 0), ("project:no-status", "No status"));
        assert_eq!(fetched.cut, [Part::Stories(None)]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_clock_of_github_counts() {
        let world = World::new(of(vec![item(closed(1, 5), &json!({}))])).await;
        let page = json!({"first": 50, "hasStatus": true, "status": "Status"});
        let page = world.shop.lock().expect("lock").items(&page);
        let later = Timestamp::now() + jiff::SignedDuration::from_hours(20 * 24);
        let later = later.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string();
        world.edit(|shop| shop.broken_items = Some(page.header("Date", &later)));
        assert!(keys(&world.all().await).is_empty());
    }
}

mod refusals {
    //! What the user hears when GitHub refuses something.

    use super::*;

    const SCOPES: &str = "Your token has not been granted the required scopes to execute this \
                          query. The 'projectV2' field requires one of the following scopes: \
                          ['read:project'], but your token has only been granted the: ['repo'] \
                          scopes. Please modify your token's scopes at: \
                          https://github.com/settings/tokens.";

    #[tokio::test(start_paused = true)]
    async fn the_right_for_projects_is_named_whatever_comes_beside_the_error() {
        let error = json!({"type": "INSUFFICIENT_SCOPES", "message": SCOPES});
        for body in [
            json!({"errors": [error]}),
            json!({"data": null, "errors": [error]}),
            json!({"data": {"repositoryOwner": null}, "errors": [error]}),
            json!({"data": {"repositoryOwner": {"projectV2": null}}, "errors": [error]}),
        ] {
            let mut shop = of(vec![todo(1)]);
            shop.broken = Some(Reply::json(200, &body));
            let fetched = read(shop).await;
            assert_eq!(keys(&fetched), ["shop/pay#99"]);
            let problem = &fetched.problems[0];
            assert!(problem.contains("gh auth refresh -s project"), "{problem}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn another_right_keeps_the_words_of_github() {
        let words = "The 'x' field requires one of the following scopes: ['read:org'], but your \
                     token has only been granted the: ['project'] scopes.";
        for words in [words, "Resource not accessible by a project token"] {
            let error = json!({"type": "INSUFFICIENT_SCOPES", "message": words});
            let mut shop = of(vec![todo(1)]);
            shop.broken = Some(Reply::json(
                200,
                &json!({"data": {"repositoryOwner": null}, "errors": [error]}),
            ));
            let fetched = read(shop).await;
            let problem = &fetched.problems[0];
            assert!(problem.contains(words), "{problem}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_passing_error_at_the_project_keeps_the_old_board() {
        let world = World::new(of(vec![todo(1)])).await;
        world.all().await;
        let nothing = json!({"repositoryOwner": {"projectV2": null}});
        let refused = [("SERVICE_UNAVAILABLE", "repositoryOwner.projectV2")];
        world.edit(|shop| shop.broken = Some(Reply::graph(&nothing, &refused)));
        advance(Duration::from_secs(61)).await;
        let fetched = world.all().await;
        assert_eq!(keys(&fetched), ["shop/pay#1"]);
        assert!(fetched.problems[0].contains("SERVICE_UNAVAILABLE"));
    }

    /// Before the first look the repos have to do, later the old board says more.
    #[tokio::test(start_paused = true)]
    async fn a_login_through_the_organization_brings_the_repos_only_at_first() {
        let error = json!({"type": "FORBIDDEN", "message": "Resource protected by \
            organization SAML enforcement.", "extensions": {"saml_failure": true}});
        let body = json!({"data": {"repositoryOwner": null}, "errors": [error]});
        let world = World::new(of(vec![todo(1)])).await;
        world.edit(|shop| shop.broken = Some(Reply::json(200, &body)));
        assert_eq!(keys(&world.all().await), ["shop/pay#99"]);
        world.edit(|shop| shop.broken = None);
        advance(Duration::from_secs(61)).await;
        assert_eq!(keys(&world.all().await), ["shop/pay#1"]);
        world.edit(|shop| shop.broken = Some(Reply::json(200, &body)));
        advance(Duration::from_secs(61)).await;
        assert_eq!(keys(&world.all().await), ["shop/pay#1"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_field_that_is_refused_on_a_page_has_not_changed() {
        let mut shop = of(vec![todo(1)]);
        shop.new_ids = HashMap::from([("status", Value::Null)]);
        shop.errors = vec![("FORBIDDEN", "repositoryOwner.projectV2.status")];
        let error = World::new(shop).await.error().await;
        let expected = "GitHub didn't give all fields of the Project. GitHub doesn't let your \
                        login do this: Something is FORBIDDEN";
        assert_eq!(error, expected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_names_the_project() {
        let error = json!({"message": "Not today"});
        let mut shop = of(vec![todo(1)]);
        shop.broken = Some(Reply::json(200, &json!({"errors": [error]})));
        assert_eq!(World::new(shop).await.error().await, "shop/7: Not today.");
    }

    #[tokio::test(start_paused = true)]
    async fn both_errors_are_said_if_the_repos_fail_too() {
        let mut shop = of(vec![todo(1)]);
        shop.broken = Some(lacks_scope());
        let error = World::with(shop, "shop/7", vec!["pay".into()]).await;
        let error = error.error().await;
        assert!(error.contains("gh auth refresh -s project"), "{error}");
        assert!(error.contains("with its owner"), "{error}");
        // Also if the second one passes.
        let mut shop = of(vec![todo(1)]);
        shop.broken = Some(lacks_scope());
        shop.broken_repos = Some(Reply::json(500, &json!({"message": "Something broke"})));
        let world = World::new(shop).await;
        let fetched = world.issues.fetch(&Ask::everything()).await;
        let Err(PortError::NoAnswer(error)) = fetched else {
            panic!("{fetched:?}");
        };
        assert!(error.contains("gh auth refresh -s project"), "{error}");
        assert!(error.contains("GitHub has a problem"), "{error}");
    }
}
