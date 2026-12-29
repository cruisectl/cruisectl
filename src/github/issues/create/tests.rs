//! New issues against a GitHub that has one repo and one Project. Time is paused.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::SignedDuration;
use tokio::time::advance;

use super::*;
use crate::github::fake::{Data, Fake, Reply, Seen};
use crate::github::issues::Issues;
use crate::github::issues::tests::{questions, with};
use crate::github::tests::start;
use crate::ports::Jira;

const TEXT: &str = "## Why\n\nSome totals are *wrong*.";

fn named(name: &str) -> Value {
    json!({"id": format!("T_{name}"), "name": name, "isEnabled": true})
}

/// What the repo and the Project have, and what goes wrong with them.
struct Shop {
    /// What the repo says about itself, as in every question.
    place: Value,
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
    takes: Duration,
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
                "issueTypes": {"nodes": [named("Bug"), named("Feature")]},
            }),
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
        }
    }
}

type Handler = fn(&mut Shop, &Value) -> Value;

impl Shop {
    fn form(&mut self, asked: &Value) -> Value {
        let start = asked["after"]
            .as_str()
            .map_or(0, |at| at.parse().expect("a place"));
        let end = self.people.len().min(start + 100);
        let nodes = self.people[start..end].iter();
        let nodes: Vec<_> = nodes
            .map(|login| json!({"id": format!("U_{login}"), "login": login}))
            .collect();
        let next = json!({"hasNextPage": end < self.people.len(), "endCursor": end.to_string()});
        let people = json!({"assignableUsers": {"pageInfo": next, "nodes": nodes}});
        json!({"repository": with(self.place.clone(), &people)})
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
            let nodes = all.into_iter().flatten().map(|id| json!({"id": id}));
            json!({"nodes": nodes.collect::<Vec<_>>()})
        };
        let kind = asked["type"]
            .as_str()
            .filter(|_| !self.drops.contains(&"type"));
        let is_there = !asked["projects"].is_null() && !self.drops.contains(&"projects");
        let places: Vec<_> = is_there
            .then(|| json!({"id": format!("PVTI_{id}"), "project": {"id": "PVT_7"}}))
            .into_iter()
            .collect();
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
            "issueType": kind.map(|id| json!({"id": id})),
            "projectItems": {"nodes": places},
        });
        if is_there {
            self.on_project.push(id);
        }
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

    /// The newest one first.
    fn since(&mut self, asked: &Value) -> Value {
        let start = asked["after"]
            .as_str()
            .map_or(0, |at| at.parse().expect("a place"));
        let all: Vec<_> = self.issues.iter().rev().cloned().collect();
        let end = all.len().min(start + 2);
        let next = json!({"hasNextPage": end < all.len(), "endCursor": end.to_string()});
        json!({"repository": {"issues": {"pageInfo": next, "nodes": all[start..end]}}})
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
                if let Some(reply) = shop.broken.get(name) {
                    return reply.clone();
                }
                let answer = handler(&mut shop, asked);
                if let Some(lost) = shop.lost.clone().filter(|_| name == "CreateIssue") {
                    return lost;
                }
                let errors = shop.errors.get(name).cloned().unwrap_or_default();
                Reply::graph(&answer, &errors).after(shop.takes)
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

    async fn find(&self, lost: &LostStory) -> Result<Option<(Uuid, Created)>, PortError> {
        self.issues.find_created(lost).await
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

fn lost() -> LostStory {
    LostStory {
        project: "shop/pay".into(),
        marks: vec![Uuid::from_u128(6), Uuid::from_u128(7)],
        title: "Round the totals".into(),
        text: TEXT.into(),
        since: Timestamp::now(),
    }
}

fn key_of(number: u64) -> crate::domain::StoryKey {
    key("shop/pay", number)
}

/// An issue of the user, or of somebody else, from so many seconds ago.
fn there(number: u64, seconds_ago: i64) -> Value {
    json!({
        "id": format!("I_{number}"),
        "number": number,
        "title": "Round the totals",
        "body": TEXT,
        "createdAt": Timestamp::now() - SignedDuration::from_secs(seconds_ago),
        "viewerDidAuthor": true,
        "repository": {"nameWithOwner": "shop/pay"},
    })
}

fn having(issues: Vec<Value>) -> Shop {
    Shop {
        issues,
        ..Shop::default()
    }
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
    let gone = world.issues.form(None, Some("Epic")).await;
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
    for (count, shown) in [(250, 250), (900, 500)] {
        let world = World::new(Shop {
            people: vec!["lena"; count],
            ..Shop::default()
        });
        let form = world.await.form().await;
        assert_eq!(form.fields[1].options().expect("people").len(), shown);
    }
}

#[tokio::test(start_paused = true)]
async fn nobody_creates_an_issue_where_there_can_be_none() {
    for (name, value, why) in [
        ("isArchived", true, ARCHIVED),
        ("hasIssuesEnabled", false, NO_ISSUES),
    ] {
        let mut shop = Shop::default();
        shop.place[name] = value.into();
        let world = World::new(shop).await;
        let form = world.issues.form(None, None).await;
        assert_eq!(form, Err(PortError::Refused(why.into())));
        assert_eq!(world.refusal(&story()).await, why);
    }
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
    assert_eq!(
        issue["labels"],
        json!({"nodes": [{"id": "L_bug"}, {"id": "L_tax"}]})
    );
    assert_eq!(issue["assignees"], json!({"nodes": [{"id": "U_lena"}]}));
    assert_eq!(issue["issueType"], json!({"id": "T_Bug"}));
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
    assert!(!world.asked().contains(&"AddIssue".into()));
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_github_did_not_put_on_the_project_is_added() {
    let shop = || Shop {
        drops: vec!["projects"],
        ..Shop::default()
    };
    let world = World::on_project(shop()).await;
    let created = world.issues.create(&story()).await.expect("created");
    assert_eq!(created.left_out, [""; 0]);
    assert_eq!(world.get(|shop| shop.on_project.clone()), ["I_100"]);

    let nothing = Reply::json(200, &json!({"data": {"made": {"item": null}}}));
    for broken in [Reply::text(502, ""), nothing] {
        let world = World::on_project(shop()).await;
        world.edit(|shop| shop.broken = [("AddIssue", broken)].into());
        let created = world.issues.create(&story()).await.expect("created");
        assert_eq!(created.left_out, ["project"]);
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
async fn an_issue_is_found_again_after_a_lost_answer() {
    let world = World::new(Shop {
        lost: Some(Reply::text(502, "")),
        ..Shop::default()
    })
    .await;
    let lost = lost();
    assert_eq!(world.find(&lost).await, Ok(None));
    world.issues.create(&story()).await.expect_err("no answer");
    advance(Duration::from_secs(120)).await;

    let (mark, found) = world
        .find(&lost)
        .await
        .expect("an answer")
        .expect("an issue");

    assert_eq!(mark, Uuid::from_u128(7));
    assert_eq!((&*found.id.0, found.key), ("I_100", key_of(100)));
}

#[tokio::test(start_paused = true)]
async fn only_an_own_issue_with_the_same_words_since_then_counts() {
    let changed = |changes: Value| with(there(5, 0), &changes);
    for (issue, is_it) in [
        (changed(json!({})), true),
        (
            changed(json!({"body": format!("{}\r\n", TEXT.replace('\n', "\r\n"))})),
            true,
        ),
        (changed(json!({"title": "Round the total"})), false),
        (changed(json!({"body": "Another text"})), false),
        (changed(json!({"viewerDidAuthor": false})), false),
        (there(5, 3), true),
        (there(5, 60), false),
    ] {
        let world = World::new(having(vec![issue.clone()])).await;
        let found = world.find(&lost()).await.expect("an answer");
        assert_eq!(found.is_some(), is_it, "{issue}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_look_goes_back_to_the_first_try() {
    let other = |number| with(there(number, 10), &json!({"title": "Another one"}));
    // Those from before that aren't read.
    let old = [there(8, 990), there(9, 980), there(10, 970)];
    let new = [there(1, 900), there(2, 100), other(3), other(4), other(5)];
    let issues = old.into_iter().chain(new).collect();
    let world = World::new(having(issues)).await;
    let since = |seconds| LostStory {
        since: Timestamp::now() - SignedDuration::from_secs(seconds),
        ..lost()
    };
    let found = world.find(&since(200)).await.expect("an answer");
    assert_eq!(found.expect("an issue").1.key, key_of(2));
    assert_eq!(world.asked(), ["IssuesSince"; 3]);
    assert_eq!(world.find(&since(50)).await, Ok(None));
}

#[tokio::test(start_paused = true)]
async fn two_issues_that_fit_are_named() {
    let world = World::new(having(vec![there(5, 0), there(6, 0)])).await;
    let why = "shop/pay#6 and shop/pay#5 both have this title and this text. Look at them on \
               GitHub, then throw this draft away.";
    assert_eq!(
        world.find(&lost()).await,
        Err(PortError::Refused(why.into()))
    );
}

/// Otherwise the user would create it twice.
#[tokio::test(start_paused = true)]
async fn an_issue_that_github_may_hide_is_not_called_missing() {
    let world = World::new(having(vec![Value::Null])).await;
    let hidden = world.find(&lost()).await;
    assert_eq!(hidden, Err(PortError::Refused(NOT_ALL.into())));

    let other = with(there(5, 0), &json!({"title": "Another one"}));
    let world = World::new(having(vec![other])).await;
    let denied = vec![("FORBIDDEN", "repository.issues")];
    world.edit(|shop| _ = shop.errors.insert("IssuesSince", denied));
    let denied = world.find(&lost()).await.expect_err("should fail");
    assert!(denied.to_string().starts_with(NOT_ALL), "{denied}");

    let many = (0..50).map(|number| with(there(number, 0), &json!({"title": "Another one"})));
    let world = World::new(having(many.collect())).await;
    let endless = world.find(&lost()).await;
    assert_eq!(endless, Err(PortError::Refused(NOT_ALL.into())));
}
