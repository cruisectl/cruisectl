//! New issues against a GitHub that has one repo and one Project. Time is paused.

mod find;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::Timestamp;
use uuid::Uuid;

use super::*;
use crate::github::fake::{Data, Fake, GitHubReply, Reply, Seen};
use crate::github::issues::Issues;
use crate::github::issues::tests::{questions, with};
use crate::github::tests::start;
use crate::ports::{CHANGE_LIMIT, Jira, LostStory, LostStoryFate};

const TEXT: &str = "## Why\n\nSome totals are *wrong*.";

fn named(name: &str) -> Value {
    json!({"id": format!("T_{name}"), "name": name, "isEnabled": true})
}

/// Such as `L_bug`, which has its name in its ID.
fn with_name(id: &Value) -> Value {
    let name = id.as_str().and_then(|id| id.split_once('_'));
    json!({"id": id, "name": name.expect("an ID").1})
}

/// What the repo and the Project have, and what goes wrong with them.
struct Shop {
    /// What the repo says about itself, as in every question.
    place: Value,
    /// What is different in `shop/web`.
    web: Value,
    labels: Vec<&'static str>,
    people: Vec<&'static str>,
    issues: Vec<Value>,
    /// The issues that are on the Project.
    on_project: Vec<String>,
    points: HashMap<String, Value>,
    can_update: Value,
    fields: Vec<Value>,
    /// What GitHub drops from a new issue without a word.
    drops: Vec<&'static str>,
    /// Errors as pairs of type and path, by the name of the question.
    errors: HashMap<&'static str, Vec<(&'static str, &'static str)>>,
    /// The answer to a question or a change of this name. A change isn't made then.
    broken: HashMap<&'static str, Reply>,
    /// The answer to a new issue after it was made.
    lost: Option<Reply>,
    /// How long all answers take.
    takes: Duration,
    /// How long those of this name take.
    slow: HashMap<&'static str, Duration>,
    /// The name of the user, if it isn't the one that the login began with.
    renamed: Option<&'static str>,
    /// From here on, an error comes with the list of people.
    denied_from: Option<usize>,
    /// From here on, GitHub gives no list of people.
    no_people_from: Option<usize>,
    /// From here on, nothing comes of the list of people.
    broken_from: Option<usize>,
    /// How many issues of a page are on the next one again, since new ones came.
    overlap: usize,
}

impl Default for Shop {
    fn default() -> Self {
        Self {
            place: json!({
                "id": "R_1",
                "nameWithOwner": "shop/pay",
                "viewerPermission": "WRITE",
                "isArchived": false,
                "hasIssuesEnabled": true,
                "isPrivate": true,
                "issueTypes": {"nodes": [named("Bug"), named("Feature")]},
            }),
            web: json!({"nameWithOwner": "shop/web"}),
            labels: vec!["bug", "tax"],
            people: vec!["alex", "lena"],
            issues: Vec::new(),
            on_project: Vec::new(),
            points: HashMap::new(),
            can_update: Value::Null,
            fields: vec![json!({"id": "F_points", "name": "Estimate", "dataType": "NUMBER"})],
            drops: Vec::new(),
            errors: HashMap::new(),
            broken: HashMap::new(),
            lost: None,
            takes: Duration::ZERO,
            slow: HashMap::new(),
            renamed: None,
            denied_from: None,
            no_people_from: None,
            broken_from: None,
            overlap: 0,
        }
    }
}

/// Somebody whom GitHub doesn't show.
const HIDDEN: &str = "";
const LACKS_PEOPLE: &str = "GitHub didn't give all people who can get this issue.";

type Handler = fn(&mut Shop, &Value) -> Value;

impl Shop {
    fn form(&mut self, asked: &Value) -> Value {
        let start = asked["after"]
            .as_str()
            .map_or(0, |at| at.parse().expect("a place"));
        let end = self.people.len().min(start + 100);
        let nodes = self.people[start..end].iter();
        let nodes: Vec<_> = nodes
            .map(|login| match *login {
                HIDDEN => Value::Null,
                login => json!({"id": format!("U_{login}"), "login": login}),
            })
            .collect();
        let next = json!({"hasNextPage": end < self.people.len(), "endCursor": end.to_string()});
        let mut people = json!({"assignableUsers": {"pageInfo": next, "nodes": nodes}});
        if self.denied_from.is_some_and(|from| start >= from) {
            let denied = vec![("FORBIDDEN", "repository.assignableUsers")];
            self.errors.insert("IssueForm", denied);
        }
        if self.no_people_from.is_some_and(|from| start >= from) {
            people["assignableUsers"] = Value::Null;
        }
        let mut place = self.place.clone();
        if asked["name"] == "web" {
            place = with(place, &self.web);
        }
        json!({"repository": with(place, &people)})
    }

    fn before(&mut self, asked: &Value) -> Value {
        let mut repo = self.place.clone();
        for at in 0..MOST_LABELS {
            let Some(name) = asked[format!("label{at}")].as_str() else {
                break;
            };
            // GitHub doesn't tell capital letters apart here.
            let label = self.labels.iter().find(|it| it.eq_ignore_ascii_case(name));
            repo[format!("label{at}")] = json!(label.map(|it| json!({"id": format!("L_{it}")})));
        }
        json!({"repository": repo})
    }

    fn project(&mut self, _: &Value) -> Value {
        json!({"repositoryOwner": {"planningStatuses": null, "projectV2": {
            "id": "PVT_7", "viewerCanUpdate": self.can_update, "fields": {"nodes": self.fields},
        }}})
    }

    fn create(&mut self, asked: &Value) -> Value {
        assert_eq!(asked["repo"], "R_1");
        let number = 100 + self.issues.len();
        let id = format!("I_{number}");
        let list = |name: &'static str| {
            let all = asked[name]
                .as_array()
                .filter(|_| !self.drops.contains(&name));
            let nodes = all.into_iter().flatten().map(with_name);
            json!({"nodes": nodes.collect::<Vec<_>>()})
        };
        let kind = asked["type"]
            .as_str()
            .filter(|_| !self.drops.contains(&"type"));
        let issue = json!({
            "id": id,
            "number": number,
            "title": asked["title"],
            "body": asked["body"],
            "createdAt": Timestamp::now(),
            "viewerDidAuthor": true,
            "repository": {"nameWithOwner": "shop/pay"},
            "labels": list("labels"),
            "assignees": list("people"),
            "issueType": kind.map(|id| with_name(&json!(id))),
        });
        self.issues.push(issue.clone());
        json!({"made": {"issue": issue}})
    }

    fn add(&mut self, asked: &Value) -> Value {
        assert_eq!(asked["project"], "PVT_7");
        let id = asked["issue"].as_str().expect("an ID").to_string();
        let item = format!("PVTI_{id}");
        self.on_project.push(id);
        json!({"made": {"item": {"id": item}}})
    }

    fn places(&mut self, asked: &Value) -> Value {
        let id = asked["issue"].as_str().expect("an ID").to_string();
        let mut nodes = vec![json!({"id": "PVTI_other", "project": {"id": "PVT_1"}})];
        if self.on_project.contains(&id) {
            nodes.push(json!({"id": format!("PVTI_{id}"), "project": {"id": "PVT_7"}}));
        }
        json!({"node": {"projectItems": {"nodes": nodes}}})
    }

    fn estimate(&mut self, asked: &Value) -> Value {
        assert_eq!(
            (&asked["project"], &asked["field"]),
            (&json!("PVT_7"), &json!("F_points"))
        );
        let item = asked["item"].as_str().expect("an ID").to_string();
        self.points.insert(item.clone(), asked["points"].clone());
        json!({"made": {"projectV2Item": {"id": item}}})
    }

    /// The newest one first, two on a page. Under another name there is nothing.
    fn since(&mut self, asked: &Value) -> Value {
        let start = asked["after"]
            .as_str()
            .map_or(0, |at| at.parse().expect("a place"));
        let me = self.renamed.unwrap_or("alex");
        let all = self.issues.iter().rev();
        let all: Vec<_> = all.filter(|_| asked["me"] == me).cloned().collect();
        let end = all.len().min(start + 2);
        let next = (end - self.overlap.min(end)).to_string();
        let next = json!({"hasNextPage": end < all.len(), "endCursor": next});
        let issues = json!({"pageInfo": next, "nodes": all[start..end]});
        json!({"viewer": {"login": me}, "repository": {"issues": issues}})
    }
}

struct World {
    fake: Fake,
    shop: Arc<Mutex<Shop>>,
    issues: Issues,
}

impl World {
    async fn new(shop: Shop) -> Self {
        Self::with(shop, false).await
    }

    async fn on_project(shop: Shop) -> Self {
        Self::with(shop, true).await
    }

    async fn with(shop: Shop, has_project: bool) -> Self {
        let shop = Arc::new(Mutex::new(shop));
        let mut data = Data::default().person("ghp_made-up-by-alex", 101, "alex");
        let handlers: [(&'static str, Handler); 8] = [
            ("IssueForm", Shop::form),
            ("BeforeIssue", Shop::before),
            ("ProjectFields", Shop::project),
            ("CreateIssue", Shop::create),
            ("AddIssue", Shop::add),
            ("PlacesOf", Shop::places),
            ("Estimate", Shop::estimate),
            ("IssuesSince", Shop::since),
        ];
        for (name, handler) in handlers {
            let shop = shop.clone();
            data = data.answers(name, move |asked| {
                let mut shop = shop.lock().expect("lock");
                let takes = shop.takes + shop.slow.get(name).copied().unwrap_or_default();
                if let Some(reply) = shop.broken.get(name) {
                    return reply.clone().after(takes);
                }
                let start = asked["after"].as_str().and_then(|at| at.parse().ok());
                let is_broken = |from| start.is_some_and(|start: usize| start >= from);
                if name == "IssueForm" && shop.broken_from.is_some_and(is_broken) {
                    return Reply::text(502, "");
                }
                let answer = handler(&mut shop, asked);
                if let Some(lost) = shop.lost.clone().filter(|_| name == "CreateIssue") {
                    return lost;
                }
                let errors = shop.errors.get(name).cloned().unwrap_or_default();
                Reply::graph(&answer, &errors).after(takes)
            });
        }
        let (fake, client) = start(data).await;
        let issues = Issues::new(client, vec!["shop/pay".into(), "shop/web".into()]);
        let issues = if has_project {
            issues.with_project("shop/7".into())
        } else {
            issues
        };
        Self { fake, shop, issues }
    }

    fn edit(&self, change: impl FnOnce(&mut Shop)) {
        change(&mut self.shop.lock().expect("lock"));
    }

    fn get<T>(&self, look: impl FnOnce(&Shop) -> T) -> T {
        look(&self.shop.lock().expect("lock"))
    }

    async fn form(&self) -> StoryForm {
        self.issues.form(None, None).await.expect("a form")
    }

    async fn refusal(&self, story: &NewStory) -> String {
        let made = self.issues.create(story).await;
        assert!(self.get(|shop| shop.issues.is_empty()));
        let error = made.expect_err("should be refused");
        let is_sure = !matches!(error, PortError::NoAnswer(_) | PortError::Other(_));
        assert!(is_sure, "{error:?}");
        error.to_string()
    }

    async fn find(&self, lost: &LostStory) -> LostStoryFate {
        self.issues.find_created(lost).await.expect("an answer")
    }

    /// The issue that has to be there.
    async fn found(&self, lost: &LostStory) -> (Uuid, Created) {
        match self.find(lost).await {
            LostStoryFate::There(mark, created) => (mark, created),
            other => panic!("an issue, not {other:?}"),
        }
    }

    fn asked(&self) -> Vec<String> {
        let names = questions(&self.fake);
        names.iter().filter_map(Seen::operation).collect()
    }
}

fn story() -> NewStory {
    NewStory {
        project: "shop/pay".into(),
        kind: "Issue".into(),
        title: "Round the totals".into(),
        text: TEXT.into(),
        fields: BTreeMap::new(),
        estimate: None,
        mark: Uuid::from_u128(7),
    }
}

fn story_with_all() -> NewStory {
    let fields = [
        ("labels".to_string(), json!(["Bug", "tax", "bug"])),
        ("assignee".to_string(), json!({"accountId": "U_lena"})),
    ];
    NewStory {
        kind: "Bug".into(),
        fields: fields.into(),
        ..story()
    }
}

fn key_of(number: u64) -> crate::domain::StoryKey {
    key("shop/pay", number)
}

#[tokio::test(start_paused = true)]
async fn the_form_has_what_an_issue_can_have() {
    let world = World::new(Shop::default()).await;

    let form = world.form().await;

    assert_eq!((&*form.project, &*form.kind), ("shop/pay", "Issue"));
    assert_eq!(form.kinds, ["Issue", "Bug", "Feature"]);
    let ids: Vec<_> = form.fields.iter().map(|field| &*field.id).collect();
    assert_eq!(ids, ["labels", "assignee"]);
    let people = form.fields[1].options().expect("people");
    let people: Vec<_> = people.iter().map(|one| (&*one.via, &*one.label)).collect();
    assert_eq!(people, [("U_alex", "alex"), ("U_lena", "lena")]);
    assert!(!form.has_estimate);
    assert_eq!(form.notes, [TELLS]);
    let of_bugs = world.issues.form(Some("Shop/Pay"), Some("Bug")).await;
    assert_eq!(of_bugs.expect("a form").kind, "Bug");
}

#[tokio::test(start_paused = true)]
async fn the_types_are_those_that_the_repo_offers() {
    let off = with(named("Epic"), &json!({"isEnabled": false}));
    let same = json!({"nodes": [named("Task"), named("Issue"), off]});
    for (types, kinds) in [(Value::Null, vec!["Issue"]), (same, vec!["Task", "Issue"])] {
        let mut shop = Shop::default();
        shop.place["issueTypes"] = types;
        let world = World::new(shop).await;
        assert_eq!(world.form().await.kinds, kinds);
    }
    let world = World::new(Shop::default()).await;
    let gone = world.issues.form(Some("shop/pay"), Some("Epic")).await;
    let why = "shop/pay has no issue type Epic any more. Pick another one.";
    assert_eq!(gone, Err(PortError::Refused(why.into())));
}

#[tokio::test(start_paused = true)]
async fn types_that_github_does_not_tell_are_not_missing() {
    let mut shop = Shop::default();
    shop.place["issueTypes"] = Value::Null;
    let denied = vec![("FORBIDDEN", "repository.issueTypes")];
    shop.errors.insert("IssueForm", denied.clone());
    shop.errors.insert("BeforeIssue", denied);
    let world = World::new(shop).await;

    assert!(world.issues.form(None, None).await.is_err());
    world.refusal(&story()).await;
}

/// GitHub would drop them without a word.
#[tokio::test(start_paused = true)]
async fn who_may_only_read_a_repo_gives_an_issue_no_labels_and_nobody() {
    let mut shop = Shop::default();
    shop.place["viewerPermission"] = "READ".into();
    let world = World::new(shop).await;

    assert_eq!(world.form().await.fields, []);
    let created = world.issues.create(&story_with_all()).await;

    assert_eq!(
        created.expect("created").left_out,
        ["assignee", "labels", "type"]
    );
    assert_eq!(
        world.get(|shop| shop.issues[0]["labels"].clone()),
        json!({"nodes": []})
    );
}

#[tokio::test(start_paused = true)]
async fn all_people_are_offered_up_to_a_limit() {
    for (count, shown, notes) in [
        (250, 250, vec![TELLS]),
        (500, 500, vec![TELLS]),
        (900, 500, vec![FIRST_PEOPLE, TELLS]),
    ] {
        let world = World::new(Shop {
            people: vec!["lena"; count],
            ..Shop::default()
        });
        let form = world.await.form().await;
        assert_eq!(form.fields[1].options().expect("people").len(), shown);
        assert_eq!(form.notes, notes);
    }
}

/// Without a word, somebody who isn't in the list would seem to have no right for the repo.
#[tokio::test(start_paused = true)]
async fn a_short_list_of_people_says_so() {
    let many = || vec!["lena"; 250];
    let hidden = Shop {
        people: vec!["lena", HIDDEN],
        ..Shop::default()
    };
    let hidden_later = Shop {
        people: [many(), vec![HIDDEN]].concat(),
        ..Shop::default()
    };
    let refused = Shop {
        denied_from: Some(0),
        ..Shop::default()
    };
    let refused_later = Shop {
        people: many(),
        denied_from: Some(200),
        ..Shop::default()
    };
    let gone_later = Shop {
        people: many(),
        no_people_from: Some(100),
        ..Shop::default()
    };
    let broken_later = Shop {
        people: many(),
        broken_from: Some(100),
        ..Shop::default()
    };
    for (shop, shown, has_reason) in [
        (hidden, 1, false),
        (hidden_later, 250, false),
        (refused, 2, true),
        (refused_later, 250, true),
        (gone_later, 100, false),
        (broken_later, 100, true),
    ] {
        let form = World::new(shop).await.form().await;
        assert_eq!(form.fields[1].options().expect("people").len(), shown);
        assert_eq!(form.notes.len(), 2);
        assert!(form.notes[0].starts_with(LACKS_PEOPLE), "{:?}", form.notes);
        assert_eq!(form.notes[0].len() > LACKS_PEOPLE.len(), has_reason);
    }

    let world = World::new(Shop {
        no_people_from: Some(0),
        denied_from: Some(0),
        ..Shop::default()
    })
    .await;
    let form = world.form().await;
    let ids: Vec<_> = form.fields.iter().map(|field| &*field.id).collect();
    assert_eq!(ids, ["labels"]);
    assert!(form.notes[0].len() > LACKS_PEOPLE.len(), "{:?}", form.notes);
}

/// The first page came, so there is a form.
#[tokio::test(start_paused = true)]
async fn a_list_of_people_that_does_not_end_is_short() {
    let mut shop = Shop::default();
    for after in [Value::Null, "same".into()] {
        let next = json!({"hasNextPage": true, "endCursor": after});
        let people = json!({"pageInfo": next, "nodes": [{"id": "U_lena", "login": "lena"}]});
        let place = with(shop.place.clone(), &json!({"assignableUsers": people}));
        let answer = Reply::graph(&json!({"repository": place}), &[]);
        shop.broken = [("IssueForm", answer)].into();
        let world = World::new(shop).await;
        let form = world.form().await;
        assert_eq!(form.notes, [LACKS_PEOPLE, TELLS]);
        assert!(world.asked().len() <= 2, "{:?}", world.asked());
        shop = Shop::default();
    }
}

#[tokio::test(start_paused = true)]
async fn nobody_creates_an_issue_where_there_can_be_none() {
    let archived = |repo: &str| format!("{repo} is archived, so nobody can create issues in it.");
    let is_off = |repo: &str| {
        format!("Issues are turned off in {repo}. Turn them on in its settings on GitHub.")
    };
    for (name, value, of_pay, of_web) in [
        (
            "isArchived",
            true,
            archived("shop/pay"),
            archived("shop/web"),
        ),
        (
            "hasIssuesEnabled",
            false,
            is_off("shop/pay"),
            is_off("shop/web"),
        ),
    ] {
        let mut shop = Shop::default();
        shop.place[name] = value.into();
        let world = World::new(shop).await;
        let form = world.issues.form(Some("shop/pay"), None).await;
        assert_eq!(form, Err(PortError::Refused(of_pay.clone())));
        assert_eq!(world.refusal(&story()).await, of_pay);
        // None of them takes any.
        let form = world.issues.form(None, None).await;
        let both = format!("{of_pay} {of_web}");
        assert_eq!(form, Err(PortError::Refused(both)));

        world.edit(|shop| shop.web[name] = (!value).into());
        let form = world.form().await;
        assert_eq!(form.project, "shop/web");
        assert_eq!(form.projects, ["shop/pay", "shop/web"]);
        assert_eq!(form.notes, [&*of_pay, TELLS]);
    }
}

/// Another repo doesn't help then.
#[tokio::test(start_paused = true)]
async fn a_form_that_did_not_come_is_not_asked_for_in_another_repo() {
    let answer = Reply::text(502, "");
    let world = World::new(Shop {
        broken: [("IssueForm", answer)].into(),
        ..Shop::default()
    })
    .await;
    let form = world.issues.form(None, None).await;
    assert!(matches!(form, Err(PortError::NoAnswer(_))), "{form:?}");
    let names = questions(&world.fake);
    let asks_for_web = |seen: &Seen| seen.json()["variables"]["name"] == "web";
    assert!(!names.iter().any(asks_for_web));
}

#[tokio::test(start_paused = true)]
async fn a_repo_that_can_not_be_seen_is_named() {
    let not_found = Reply::graph(&json!({"repository": null}), &[("NOT_FOUND", "repository")]);
    let world = World::new(Shop {
        broken: [("IssueForm", not_found)].into(),
        ..Shop::default()
    })
    .await;
    let form = world.issues.form(Some("shop/pay"), None).await;
    let why = "shop/pay: Not found, or your login may not see it.";
    assert_eq!(form, Err(PortError::Refused(why.into())));
}

/// They are known without a question.
#[tokio::test(start_paused = true)]
async fn the_repos_for_a_new_issue_are_those_of_the_settings() {
    let world = World::new(Shop::default()).await;
    let projects = world.issues.projects().await;
    assert_eq!(projects, Ok(vec!["shop/pay".into(), "shop/web".into()]));
    assert_eq!(world.asked(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn an_issue_only_goes_into_a_repo_of_the_settings() {
    let world = World::new(Shop::default()).await;
    let elsewhere = NewStory {
        project: "shop/other".into(),
        ..story()
    };
    let why = "The settings don't name shop/other any more, under [issues]. Pick another repo.";
    assert_eq!(world.refusal(&elsewhere).await, why);
    let form = world.issues.form(Some("shop/other"), None).await;
    assert_eq!(form, Err(PortError::Refused(why.into())));
    assert_eq!(world.asked(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn an_issue_is_created_with_all_that_it_has() {
    let world = World::new(Shop::default()).await;

    let created = world
        .issues
        .create(&story_with_all())
        .await
        .expect("created");

    assert_eq!((&*created.id.0, created.key), ("I_100", key_of(100)));
    assert_eq!(created.left_out, [""; 0]);
    let issue = world.get(|shop| shop.issues[0].clone());
    assert_eq!(
        (&issue["title"], &issue["body"]),
        (&json!("Round the totals"), &json!(TEXT))
    );
    let all = |ids: &[&str]| -> Value {
        let nodes: Vec<_> = ids.iter().map(|id| with_name(&json!(id))).collect();
        json!({"nodes": nodes})
    };
    assert_eq!(issue["labels"], all(&["L_bug", "L_tax"]));
    assert_eq!(issue["assignees"], all(&["U_lena"]));
    assert_eq!(issue["issueType"]["id"], "T_Bug");
    assert_eq!(world.asked(), ["BeforeIssue", "CreateIssue"]);
}

#[tokio::test(start_paused = true)]
async fn what_github_drops_is_said() {
    for (dropped, name) in [
        ("labels", "labels"),
        ("people", "assignee"),
        ("type", "type"),
    ] {
        let world = World::new(Shop {
            drops: vec![dropped],
            ..Shop::default()
        });
        let created = world.await.issues.create(&story_with_all()).await;
        assert_eq!(created.expect("created").left_out, [name]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_field_that_issues_do_not_have_is_said() {
    let world = World::new(Shop::default()).await;
    let mut story = story();
    story
        .fields
        .insert("parent".into(), json!({"key": "PAY-1"}));
    let created = world.issues.create(&story).await.expect("created");
    assert_eq!(created.left_out, ["parent"]);
}

#[tokio::test(start_paused = true)]
async fn an_unknown_label_stops_the_issue() {
    let world = World::new(Shop::default()).await;
    let with_labels = |labels: Value| NewStory {
        fields: [("labels".to_string(), labels)].into(),
        ..story()
    };
    let why = "shop/pay has no label urgent. Create it on GitHub, or take it out here.";
    let refusal = world.refusal(&with_labels(json!(["tax", "urgent"]))).await;
    assert_eq!(refusal, why);
    let many: Vec<_> = (0..21).map(|number| number.to_string()).collect();
    let refusal = world.refusal(&with_labels(json!(many))).await;
    assert_eq!(refusal, "cruisectl gives an issue at most 20 labels.");
    // It may be there, so nobody should create it.
    let denied = vec![("FORBIDDEN", "repository.label0")];
    world.edit(|shop| {
        shop.errors.insert("BeforeIssue", denied);
        shop.labels.clear();
    });
    let refusal = world.refusal(&with_labels(json!(["tax"]))).await;
    assert!(!refusal.contains("no label"), "{refusal}");
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_leaves_open_whether_the_issue_is_there() {
    let nothing = Reply::json(200, &json!({"data": {"made": {"issue": null}}}));
    for lost in [Reply::text(502, ""), Reply::text(200, "?"), nothing] {
        let world = World::new(Shop {
            lost: Some(lost),
            ..Shop::default()
        });
        let created = world.await.issues.create(&story()).await;
        assert!(
            matches!(created, Err(PortError::NoAnswer(_))),
            "{created:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_is_created_if_the_repo_can_not_be_read() {
    let world = World::on_project(Shop::default()).await;
    for name in ["BeforeIssue", "ProjectFields"] {
        world.edit(|shop| shop.broken = [(name, Reply::text(502, ""))].into());
        world.refusal(&story()).await;
    }
    assert!(!world.asked().contains(&"CreateIssue".into()));
}

#[tokio::test(start_paused = true)]
async fn an_issue_is_not_sent_after_a_long_look() {
    let world = World::new(Shop {
        takes: Duration::from_secs(9),
        ..Shop::default()
    });
    world.await.refusal(&story()).await;
}

#[tokio::test(start_paused = true)]
async fn the_form_does_not_wait_for_all_names_forever() {
    let world = World::on_project(Shop {
        people: vec!["lena"; 450],
        takes: Duration::from_secs(5),
        ..Shop::default()
    })
    .await;
    let start = Instant::now();
    let form = world.form().await;
    let shown = form.fields[1].options().expect("people").len();
    assert!((1..450).contains(&shown), "{shown}");
    assert!(form.notes[0].starts_with(LACKS_PEOPLE), "{:?}", form.notes);
    // This was asked before the names.
    assert!(form.has_estimate);
    assert!(start.elapsed() < CHANGE_LIMIT, "{:?}", start.elapsed());
}

#[tokio::test(start_paused = true)]
async fn names_from_github_are_made_safe() {
    let mut shop = Shop {
        people: vec!["lena\u{1b}[31m"],
        ..Shop::default()
    };
    shop.place["nameWithOwner"] = "shop/pay\u{202e}".into();
    let world = World::new(shop).await;
    let is_safe = |text: &str| !text.contains(['\u{1b}', '\u{202e}']);
    let form = world.form().await;
    let people = form.fields[1].options().expect("people");
    assert!(is_safe(&people[0].label), "{people:?}");
    let gone = world.issues.form(None, Some("Epic\u{1b}[31m")).await;
    let gone = gone.expect_err("no such type").to_string();
    assert!(gone.contains("no issue type") && is_safe(&gone), "{gone:?}");
    let story = NewStory {
        fields: [("labels".to_string(), json!(["urgent\u{1b}[31m"]))].into(),
        ..story()
    };
    let refusal = world.refusal(&story).await;
    assert!(
        refusal.contains("no label") && is_safe(&refusal),
        "{refusal:?}"
    );
}

/// Changes go to GitHub one after the other, and what was read may be wrong by then.
#[tokio::test(start_paused = true)]
async fn an_issue_that_waited_too_long_for_its_turn_is_not_sent() {
    let world = World::new(Shop::default()).await;
    let (one, two, three) = (story(), story(), story());
    let (four, five, six) = (story(), story(), story());
    let issues = &world.issues;
    let made = tokio::join!(
        issues.create(&one),
        issues.create(&two),
        issues.create(&three),
        issues.create(&four),
        issues.create(&five),
        issues.create(&six),
    );
    let made = [made.0, made.1, made.2, made.3, made.4, made.5];
    let refused = made.iter().filter(|made| made.is_err()).count();
    assert!(refused > 0);
    let unclear = |made: &Result<_, _>| matches!(made, Err(PortError::NoAnswer(_)));
    assert!(!made.iter().any(unclear), "{made:?}");
    assert_eq!(world.get(|shop| shop.issues.len()), made.len() - refused);
}

#[tokio::test(start_paused = true)]
async fn a_new_issue_is_on_the_project_and_gets_its_estimate() {
    let world = World::on_project(Shop::default()).await;
    assert!(world.form().await.has_estimate);

    let created = world.issues.create(&story()).await.expect("created");
    world
        .issues
        .estimate(&created.id, 0.1)
        .await
        .expect("saved");

    assert_eq!(created.left_out, [""; 0]);
    assert!(!created.has_estimate);
    assert_eq!(world.get(|shop| shop.on_project.clone()), ["I_100"]);
    assert_eq!(
        world.get(|shop| shop.points["PVTI_I_100"].clone()),
        json!(0.1)
    );
}

/// GitHub refuses each question and each change that names a field of Projects, if the login has
/// no right for them, whether it needs that field or not.
#[tokio::test(start_paused = true)]
async fn without_a_project_nothing_names_projects() {
    let world = World::new(Shop::default()).await;
    world.form().await;
    world.issues.create(&story()).await.expect("created");
    let (_, found) = world.found(&find::lost()).await;
    assert_eq!(found.left_out, [""; 0]);

    for seen in questions(&world.fake) {
        let text = seen.json()["query"]
            .as_str()
            .expect("a text")
            .to_lowercase();
        assert!(!text.contains("project"), "{text}");
    }
    // With a Project, only the two that are about it.
    let world = World::on_project(Shop::default()).await;
    world.issues.create(&story()).await.expect("created");
    let seen = questions(&world.fake);
    let about = |seen: &&Seen| {
        let text = seen.json()["query"]
            .as_str()
            .expect("a text")
            .to_lowercase();
        text.contains("project")
    };
    let about: Vec<_> = seen
        .iter()
        .filter(about)
        .filter_map(Seen::operation)
        .collect();
    assert_eq!(about, ["ProjectFields", "AddIssue"]);
}

/// As GitHub says it to a login that may not do this.
fn lacks_scope(scope: &str) -> Reply {
    let message = format!(
        "Your token has not been granted the required scopes to execute this query. The 'x' \
         field requires one of the following scopes: ['{scope}'], but your token has only been \
         granted the: ['repo'] scopes."
    );
    let error = json!({"type": "INSUFFICIENT_SCOPES", "message": message});
    Reply::json(200, &json!({"errors": [error]}))
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_does_not_get_onto_the_project_is_created_all_the_same() {
    let nothing = Reply::json(200, &json!({"data": {"made": {"item": null}}}));
    for (name, broken) in [
        ("AddIssue", Reply::text(502, "")),
        ("AddIssue", nothing),
        ("AddIssue", lacks_scope("project")),
        ("ProjectFields", lacks_scope("read:project")),
    ] {
        let world = World::on_project(Shop::default()).await;
        world.edit(|shop| shop.broken = [(name, broken)].into());
        let created = world.issues.create(&story()).await.expect("created");
        assert_eq!(created.left_out, ["project"]);
    }
}

/// The engine would take the answer for lost, and forget the issue that GitHub has named.
#[tokio::test(start_paused = true)]
async fn a_slow_project_does_not_hold_up_a_new_issue() {
    let slow = |name, seconds| (name, Duration::from_secs(seconds));
    for (slow, is_sent) in [
        (vec![slow("AddIssue", 30)], true),
        (vec![slow("CreateIssue", 12), slow("AddIssue", 30)], true),
        (vec![slow("CreateIssue", 15)], false),
    ] {
        let world = World::on_project(Shop {
            slow: slow.into_iter().collect(),
            ..Shop::default()
        })
        .await;
        let start = Instant::now();
        let created = world.issues.create(&story()).await.expect("created");
        assert!(start.elapsed() < CHANGE_LIMIT, "{:?}", start.elapsed());
        assert_eq!(created.key, key_of(100));
        assert_eq!(created.left_out, ["project"]);
        assert_eq!(world.asked().contains(&"AddIssue".into()), is_sent);
    }
}

#[tokio::test(start_paused = true)]
async fn an_issue_is_created_also_without_a_right_for_the_project() {
    let read_only = Shop {
        can_update: false.into(),
        ..Shop::default()
    };
    let gone = Shop {
        broken: [(
            "ProjectFields",
            Reply::graph(&json!({"repositoryOwner": null}), &[]),
        )]
        .into(),
        ..Shop::default()
    };
    for shop in [read_only, gone] {
        let world = World::on_project(shop).await;
        assert!(!world.form().await.has_estimate);
        let created = world.issues.create(&story()).await.expect("created");
        assert_eq!(created.left_out, ["project"]);
        assert_eq!(world.get(|shop| shop.on_project.clone()), [""; 0]);
    }
}

#[tokio::test(start_paused = true)]
async fn an_estimate_waits_until_the_issue_is_on_the_project() {
    let id = IssueId("I_100".into());
    let world = World::on_project(Shop::default()).await;
    let early = world.issues.estimate(&id, 3.0).await;
    assert!(matches!(early, Err(PortError::NotYet(_))), "{early:?}");
    let denied = vec![("FORBIDDEN", "node.projectItems.nodes.1")];
    world.edit(|shop| _ = shop.errors.insert("PlacesOf", denied));
    let hidden = world.issues.estimate(&id, 3.0).await;
    assert!(
        !matches!(hidden, Ok(()) | Err(PortError::NotYet(_))),
        "{hidden:?}"
    );

    world.edit(|shop| {
        shop.errors.clear();
        shop.on_project.push("I_100".into());
        shop.broken = [("Estimate", Reply::text(200, "?"))].into();
    });
    let unclear = world.issues.estimate(&id, 3.0).await;
    assert!(
        matches!(unclear, Err(PortError::NoAnswer(_))),
        "{unclear:?}"
    );
    world.edit(|shop| shop.fields.clear());
    let without = world.issues.estimate(&id, 3.0).await;
    let why = "The Project has no field for estimates any more.";
    assert_eq!(without, Err(PortError::Refused(why.into())));
    assert!(world.get(|shop| shop.points.is_empty()));
}

#[tokio::test(start_paused = true)]
async fn an_estimate_says_what_the_login_may_not_do() {
    let id = IssueId("I_100".into());
    let world = World::on_project(Shop {
        on_project: vec!["I_100".into()],
        broken: [("Estimate", lacks_scope("project"))].into(),
        ..Shop::default()
    })
    .await;
    let refused = world.issues.estimate(&id, 3.0).await.expect_err("no right");
    let refused = refused.to_string();
    assert!(refused.contains("gh auth refresh -s project"), "{refused}");
}

#[tokio::test(start_paused = true)]
async fn an_estimate_is_not_sent_after_a_long_look_or_a_long_wait() {
    let id = IssueId("I_100".into());
    let on_project = || Shop {
        on_project: vec!["I_100".into()],
        ..Shop::default()
    };
    let is_sure = |made: &Result<(), PortError>| {
        !matches!(made, Err(PortError::NoAnswer(_) | PortError::Other(_)))
    };
    let world = World::on_project(Shop {
        takes: Duration::from_secs(5),
        ..on_project()
    })
    .await;
    let slow = world.issues.estimate(&id, 3.0).await;
    assert!(slow.is_err() && is_sure(&slow), "{slow:?}");
    assert!(world.get(|shop| shop.points.is_empty()));

    let world = World::on_project(on_project()).await;
    let set = || world.issues.estimate(&id, 3.0);
    let made = tokio::join!(set(), set(), set(), set(), set(), set());
    let made = [made.0, made.1, made.2, made.3, made.4, made.5];
    assert!(made.iter().any(Result::is_err));
    assert!(made.iter().all(is_sure), "{made:?}");
}
