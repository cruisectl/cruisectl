//! Changes of an issue against a GitHub that has one repo and one Project. Time is paused.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::TELLS;
use crate::domain::{
    Changed, Conflict, ESTIMATE, FormKind, IssueId, Landed, OpenStory, SavedChange, StoryChange,
    StoryKey, StoryValues, TEXT, TITLE,
};
use crate::github::fake::{Data, Fake, GitHubReply, Reply, Seen};
use crate::github::issues::Issues;
use crate::github::issues::tests::questions;
use crate::github::tests::start;
use crate::ports::{Jira, PortError};

const LABELS: &str = "labels";
const ASSIGNEE: &str = "assignee";
const BODY: &str = "## Why\r\n\r\nSome totals are wrong.\r\n";

type Act = fn(&mut Shop);
type Handler = fn(&mut Shop, &Value) -> Value;

struct Shop {
    title: String,
    body: String,
    /// Empty if the issue was deleted.
    id: &'static str,
    number: u32,
    repo: &'static str,
    kind: Value,
    labels: Vec<String>,
    known_labels: Vec<&'static str>,
    people: Vec<&'static str>,
    /// How many more people can get the issue, without a way to their names.
    hidden_people: usize,
    points: Value,
    is_on_project: bool,
    fields: Vec<Value>,
    can_update_project: Value,
    can: [bool; 3],
    is_archived: bool,
    /// The editors and the texts, the newest last. The first is the text it began with.
    edits: Vec<(&'static str, String)>,
    errors: HashMap<&'static str, Vec<(&'static str, &'static str)>>,
    broken: HashMap<&'static str, Reply>,
    /// What others do between our look and our change, and right after it.
    before_change: Option<Act>,
    after_change: Option<Act>,
    /// Whether the answer to the change gets lost after GitHub made it.
    is_lost: bool,
    takes: Duration,
    /// The parts that GitHub refuses.
    refuses: Vec<&'static str>,
    /// What it says about them, if anything.
    refusal: Option<&'static str>,
    /// How many labels GitHub counts but doesn't give.
    hidden_labels: usize,
    /// How many of the newest versions GitHub names without their text.
    hidden_versions: usize,
}

impl Default for Shop {
    fn default() -> Self {
        Self {
            title: "Round the totals".into(),
            body: BODY.into(),
            id: "I_12",
            number: 12,
            repo: "shop/pay",
            kind: json!({"name": "Bug"}),
            labels: vec!["bug".into(), "good first issue".into()],
            known_labels: vec!["bug", "good first issue", "tax"],
            people: vec!["lena"],
            hidden_people: 0,
            points: json!(3.0),
            is_on_project: true,
            fields: vec![json!({"id": "F_points", "name": "Points", "dataType": "NUMBER"})],
            can_update_project: Value::Null,
            can: [true; 3],
            is_archived: false,
            edits: Vec::new(),
            errors: HashMap::new(),
            broken: HashMap::new(),
            before_change: None,
            after_change: None,
            is_lost: false,
            takes: Duration::ZERO,
            refuses: Vec::new(),
            refusal: Some("FORBIDDEN"),
            hidden_labels: 0,
            hidden_versions: 0,
        }
    }
}

fn number_of(login: &str) -> u64 {
    if login == "alex" { 101 } else { 102 }
}

impl Shop {
    fn write(&mut self, who: &'static str, text: &str) {
        if self.edits.is_empty() {
            self.edits.push(("sam", self.body.clone()));
        }
        self.body = text.into();
        self.edits.push((who, text.into()));
    }

    fn labels(&self) -> Value {
        let nodes = self.labels.iter();
        let nodes: Vec<_> = nodes
            .map(|it| json!({"id": format!("L_{it}"), "name": it}))
            .collect();
        json!({"totalCount": nodes.len() + self.hidden_labels, "nodes": nodes})
    }

    fn people(&self) -> Value {
        let nodes = self.people.iter();
        let nodes: Vec<_> = nodes
            .map(|it| json!({"id": format!("U_{it}"), "login": it}))
            .collect();
        json!({"totalCount": nodes.len(), "nodes": nodes})
    }

    fn look(&mut self, asked: &Value) -> Value {
        assert_eq!(
            (&asked["owner"], &asked["name"]),
            (&json!("shop"), &json!("pay"))
        );
        let edits = self.edits.iter().rev().take(10);
        let edits: Vec<_> = edits
            .enumerate()
            .map(|(at, (who, text))| {
                let text = (at >= self.hidden_versions).then_some(text);
                json!({"diff": text, "editor": {"login": who, "databaseId": number_of(who)}})
            })
            .collect();
        let mut issue = json!({
            "id": self.id,
            "number": self.number,
            "title": self.title,
            "body": self.body,
            "viewerCanUpdate": self.can[0],
            "viewerCanLabel": self.can[1],
            "viewerCanAssign": self.can[2],
            "issueType": self.kind,
            "repository": {"nameWithOwner": self.repo},
            "labels": self.labels(),
            "assignees": self.people(),
            "userContentEdits": {"totalCount": self.edits.len(), "nodes": edits},
        });
        if !asked["estimate"].is_null() {
            assert_eq!(asked["estimate"], "Points");
            let other =
                json!({"id": "PVTI_0", "project": {"id": "PVT_1"}, "points": {"number": 9.0}});
            let mut places = vec![other];
            if self.is_on_project {
                let points = json!({"number": self.points});
                let points = if self.points.is_null() {
                    Value::Null
                } else {
                    points
                };
                places.push(json!({"id": "PVTI_12", "project": {"id": "PVT_7"}, "points": points}));
            }
            issue["projectItems"] = json!({"nodes": places});
        }
        let mut repo = json!({
            "isArchived": self.is_archived,
            "issue": if self.id.is_empty() { Value::Null } else { issue },
        });
        for at in 0..20 {
            let Some(name) = asked[format!("label{at}")].as_str() else {
                break;
            };
            let mut known = self.known_labels.iter();
            let label = known.find(|it| it.eq_ignore_ascii_case(name));
            repo[format!("label{at}")] =
                json!(label.map(|it| json!({"id": format!("L_{it}"), "name": it})));
        }
        json!({"repository": repo})
    }

    fn form(&mut self, _: &Value) -> Value {
        let people = ["alex", "lena"].map(|it| json!({"id": format!("U_{it}"), "login": it}));
        json!({"repository": {
            "nameWithOwner": self.repo, "viewerPermission": "WRITE", "isArchived": false,
            "hasIssuesEnabled": true, "isPrivate": true, "issueTypes": null,
            "assignableUsers": {
                "pageInfo": {"hasNextPage": self.hidden_people > 0, "endCursor": null}, "nodes": people,
            },
        }})
    }

    fn project(&mut self, _: &Value) -> Value {
        json!({"repositoryOwner": {"planningStatuses": null, "projectV2": {
            "id": "PVT_7", "viewerCanUpdate": self.can_update_project,
            "fields": {"nodes": self.fields},
        }}})
    }

    fn change(&mut self, asked: &Value) -> Value {
        assert_eq!(asked["issue"], "I_12");
        if let Some(act) = self.before_change {
            act(self);
        }
        let mut made = json!({});
        if asked["hasOwn"] == true {
            made["own"] = Value::Null;
            if !self.refuses.contains(&"own") {
                if let Some(title) = asked["title"].as_str() {
                    self.title = title.trim().into();
                }
                if let Some(body) = asked["body"].as_str() {
                    self.write("alex", body);
                }
                if let Some(people) = asked["people"].as_array() {
                    let all = ["alex", "lena", "kim"];
                    let is_one = |it: &&str| people.contains(&json!(format!("U_{it}")));
                    self.people = all.into_iter().filter(is_one).collect();
                }
                made["own"] = json!({"issue": {
                    "title": self.title, "body": self.body, "assignees": self.people(),
                }});
            }
        }
        for (flag, list, name) in [("adds", "add", "added"), ("removes", "remove", "removed")] {
            if asked[flag] != true {
                assert_eq!(asked[list], json!([]));
                continue;
            }
            made[name] = Value::Null;
            if self.refuses.contains(&name) {
                continue;
            }
            for id in asked[list].as_array().expect("labels") {
                let label = id.as_str().and_then(|id| id.strip_prefix("L_"));
                let label = label.expect("a label").to_string();
                self.labels.retain(|it| *it != label);
                if name == "added" {
                    self.labels.push(label);
                }
            }
            made[name] = json!({"labelable": {"labels": self.labels()}});
        }
        if !asked["item"].is_null() {
            assert_eq!(
                [&asked["project"], &asked["item"], &asked["field"]],
                [&json!("PVT_7"), &json!("PVTI_12"), &json!("F_points")]
            );
            made["estimate"] = Value::Null;
            if !self.refuses.contains(&"estimate") {
                self.points = asked["points"].clone();
                made["estimate"] = json!({"projectV2Item": {"id": "PVTI_12"}});
            }
        }
        if let Some(act) = self.after_change {
            act(self);
        }
        made
    }
}

struct World {
    fake: Fake,
    shop: Arc<Mutex<Shop>>,
    issues: Issues,
}

impl World {
    async fn new(shop: Shop) -> Self {
        Self::with(shop, true).await
    }

    async fn with(shop: Shop, has_project: bool) -> Self {
        let shop = Arc::new(Mutex::new(shop));
        let mut data = Data::default().person("ghp_made-up-by-alex", 101, "alex");
        let handlers: [(&'static str, Handler); 4] = [
            ("IssueToEdit", Shop::look),
            ("IssueForm", Shop::form),
            ("ProjectFields", Shop::project),
            ("EditIssue", Shop::change),
        ];
        for (name, handler) in handlers {
            let shop = shop.clone();
            data = data.answers(name, move |asked| {
                let mut shop = shop.lock().expect("lock");
                if let Some(reply) = shop.broken.get(name) {
                    return reply.clone();
                }
                let answer = handler(&mut shop, asked);
                if name == "EditIssue" && shop.is_lost {
                    return Reply::says(502, "Bad gateway");
                }
                let mut errors = shop.errors.get(name).cloned().unwrap_or_default();
                if let Some(kind) = shop.refusal.filter(|_| name == "EditIssue") {
                    let refused = shop.refuses.iter();
                    let sent = refused.filter(|part| answer.get(**part).is_some());
                    errors.extend(sent.map(|part| (kind, *part)));
                }
                Reply::graph(&answer, &errors).after(shop.takes)
            });
        }
        let (fake, client) = start(data).await;
        let issues = Issues::new(client, vec!["shop/pay".into()]);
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

    async fn open(&self) -> OpenStory {
        self.issues.open_story(&key()).await.expect("an issue")
    }

    /// What the user wants, as the form makes it from the issue of now.
    async fn change(&self, after: &[(&str, Value)]) -> StoryChange {
        let open = self.open().await;
        let after = values(after);
        let before = after.keys();
        let before = before.map(|id| (id.clone(), open.base.get(id).clone()));
        StoryChange {
            id: open.id.clone(),
            key: open.key.clone(),
            before: before.collect(),
            after,
            replaces: StoryValues::new(),
            drops: Vec::new(),
            exact: false,
            mark: None,
        }
    }

    async fn saved(&self, change: &StoryChange) -> SavedChange {
        match self.issues.edit_story(change).await.expect("a change") {
            Changed::Saved(saved) => *saved,
            other => panic!("{other:?}"),
        }
    }

    async fn conflicts(&self, change: &StoryChange) -> Vec<Conflict> {
        let before = self.sent();
        let made = self.issues.edit_story(change).await.expect("an answer");
        assert_eq!(self.sent(), before, "nothing may be sent");
        match made {
            Changed::Conflict(all) => all,
            other => panic!("{other:?}"),
        }
    }

    async fn refusal(&self, change: &StoryChange) -> String {
        let before = self.sent();
        let error = self.issues.edit_story(change).await;
        let error = error.expect_err("should be refused");
        assert_eq!(self.sent(), before, "nothing may be sent");
        assert!(is_sure(&error), "{error:?}");
        error.to_string()
    }

    fn asked(&self) -> Vec<Seen> {
        questions(&self.fake)
    }

    fn sent(&self) -> usize {
        let all = self.asked();
        let all = all.iter().filter_map(Seen::operation);
        all.filter(|name| name == "EditIssue").count()
    }

    /// The last change that was sent.
    fn last_sent(&self) -> Value {
        let all = self.asked();
        let mut all = all.iter().rev();
        let last = all.find(|seen| seen.operation().as_deref() == Some("EditIssue"));
        last.expect("a change").json()
    }
}

fn is_sure(error: &PortError) -> bool {
    !matches!(error, PortError::NoAnswer(_) | PortError::Other(_))
}

fn key() -> StoryKey {
    StoryKey("shop/pay#12".into())
}

fn values(all: &[(&str, Value)]) -> StoryValues {
    let all = all.iter();
    all.map(|(id, value)| ((*id).to_string(), value.clone()))
        .collect()
}

fn person(login: &str) -> Value {
    json!({"accountId": format!("U_{login}")})
}

#[tokio::test(start_paused = true)]
async fn an_issue_opens_with_all_that_can_be_changed() {
    let w = World::new(Shop::default()).await;
    let open = w.open().await;
    assert_eq!((&open.id, &open.key), (&IssueId("I_12".into()), &key()));
    assert_eq!((&*open.project, &*open.kind), ("shop/pay", "Bug"));
    assert_eq!(open.url, "https://github.com/shop/pay/issues/12");
    assert_eq!(open.locked, [].into());
    let input = open.input();
    assert_eq!(input.title, "Round the totals");
    assert_eq!(input.text, "## Why\n\nSome totals are wrong.\n");
    assert_eq!(input.estimate, Some(3.0));
    assert_eq!(input.fields[LABELS], json!(["bug", "good first issue"]));
    assert_eq!(input.fields[ASSIGNEE], person("lena"));
    assert_eq!(open.differs(&input), StoryValues::new());

    let names: Vec<_> = open.fields.iter().map(|it| (&*it.id, &*it.name)).collect();
    assert_eq!(names, [(LABELS, "Labels"), (ASSIGNEE, "Assignee")]);
    assert_eq!(open.fields[0].kind, FormKind::Names);
    let shown = |login| open.shown(ASSIGNEE, &person(login));
    assert_eq!([shown("alex"), shown("lena")], ["alex", "lena"]);
    assert_eq!(open.notes, [TELLS]);

    w.edit(|shop| shop.hidden_people = 1);
    let lacks = "GitHub didn't give all people who can get this issue.";
    assert_eq!(w.open().await.notes, [lacks, TELLS]);
}

/// An issue can have nothing but a title.
#[tokio::test(start_paused = true)]
async fn an_issue_without_anything_opens_too() {
    let shop = Shop {
        body: String::new(),
        kind: Value::Null,
        labels: Vec::new(),
        people: Vec::new(),
        points: Value::Null,
        ..Shop::default()
    };
    let open = World::new(shop).await.open().await;
    let input = open.input();
    assert_eq!((&*open.kind, &*input.text), ("Issue", ""));
    assert_eq!((input.fields, input.estimate), ([].into(), None));
    assert!(open.has_estimate());
}

#[tokio::test(start_paused = true)]
async fn only_an_issue_on_the_project_has_an_estimate() {
    let away = Shop {
        is_on_project: false,
        ..Shop::default()
    };
    let no_field = Shop {
        fields: Vec::new(),
        ..Shop::default()
    };
    for shop in [away, no_field] {
        assert!(!World::new(shop).await.open().await.has_estimate());
    }
    let w = World::with(Shop::default(), false).await;
    assert!(!w.open().await.has_estimate());

    let closed = Shop {
        can_update_project: json!(false),
        ..Shop::default()
    };
    let open = World::new(closed).await.open().await;
    assert_eq!(open.input().estimate, Some(3.0));
    let why = "Your GitHub login can't change the Project.";
    assert_eq!(open.locked, [(ESTIMATE.into(), why.into())].into());
}

/// The board shows the issues of the repos then.
#[tokio::test(start_paused = true)]
async fn an_issue_opens_without_a_right_to_read_the_project() {
    let w = World::new(Shop::default()).await;
    let denied = Reply::graph(
        &json!({"repositoryOwner": {"planningStatuses": null, "projectV2": null}}),
        &[("FORBIDDEN", "repositoryOwner.projectV2")],
    );
    w.edit(|shop| drop(shop.broken.insert("ProjectFields", denied)));
    assert!(!w.open().await.has_estimate());

    let broken = Reply::says(502, "Bad gateway");
    w.edit(|shop| drop(shop.broken.insert("ProjectFields", broken)));
    assert!(w.issues.open_story(&key()).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn what_the_login_may_not_change_is_locked() {
    let why_of = async |shop: Shop| World::new(shop).await.open().await.locked;
    let ids = |locked: &std::collections::BTreeMap<String, String>| {
        locked.keys().cloned().collect::<Vec<_>>()
    };
    let mut shop = Shop {
        can: [false, true, true],
        ..Shop::default()
    };
    assert_eq!(ids(&why_of(shop).await), [TEXT, TITLE]);
    shop = Shop {
        can: [true, false, false],
        ..Shop::default()
    };
    let locked = why_of(shop).await;
    assert_eq!(ids(&locked), [ASSIGNEE, LABELS]);
    assert!(locked[LABELS].contains("may not change"), "{locked:?}");
    shop = Shop {
        can: [false; 3],
        is_archived: true,
        ..Shop::default()
    };
    let locked = why_of(shop).await;
    assert_eq!(ids(&locked), [ASSIGNEE, TEXT, LABELS, TITLE]);
    assert!(locked[TITLE].contains("archived"), "{locked:?}");
}

/// The form has room for one person, and a change would take the others away.
#[tokio::test(start_paused = true)]
async fn several_people_are_not_replaced_by_one() {
    let shop = Shop {
        people: vec!["alex", "lena"],
        ..Shop::default()
    };
    let locked = World::new(shop).await.open().await.locked;
    let why = "alex, lena have this issue. Change that on GitHub.";
    assert_eq!(locked, [(ASSIGNEE.into(), why.into())].into());

    // Somebody else gets it while the form is open.
    let w = World::new(Shop::default()).await;
    let change = w.change(&[(ASSIGNEE, person("alex"))]).await;
    w.edit(|shop| shop.people = vec!["lena", "kim"]);
    let conflicts = w.conflicts(&change).await;
    assert_eq!(
        (&*conflicts[0].field, &*conflicts[0].theirs),
        (ASSIGNEE, "lena, kim")
    );
}

/// Otherwise they would be gone after a change of one word.
#[tokio::test(start_paused = true)]
async fn a_text_that_would_lose_something_is_locked() {
    let shop = Shop {
        body: "Run\tthis\u{202e} now".into(),
        ..Shop::default()
    };
    let open = World::new(shop).await.open().await;
    assert!(
        open.locked[TEXT].contains("tabs or hidden"),
        "{:?}",
        open.locked
    );
    assert!(!open.input().text.contains('\u{202e}'));
}

#[tokio::test(start_paused = true)]
async fn only_what_was_changed_is_sent() {
    let w = World::new(Shop::default()).await;
    let change = w.change(&[(TITLE, json!("Round all totals"))]).await;
    let saved = w.saved(&change).await;
    assert_eq!(saved.before, values(&[(TITLE, json!("Round the totals"))]));
    assert_eq!(saved.now, values(&[(TITLE, json!("Round all totals"))]));
    assert_eq!((saved.differs, saved.refused), (Vec::new(), Vec::new()));
    assert!(!saved.is_unchecked && !saved.is_merged && saved.replaced.is_empty());
    let sent = w.last_sent()["variables"].clone();
    for name in ["body", "people", "item"] {
        assert!(sent[name].is_null(), "{sent}");
    }
    assert_eq!(
        (&sent["adds"], &sent["removes"]),
        (&json!(false), &json!(false))
    );
    w.get(|shop| assert_eq!((&*shop.body, shop.people.len()), (BODY, 1)));
}

#[tokio::test(start_paused = true)]
async fn everything_can_go_at_once() {
    let w = World::new(Shop::default()).await;
    let change = [
        (TITLE, json!("Round all totals")),
        (TEXT, json!("New\n")),
        (LABELS, json!(["good first issue", "Tax"])),
        (ASSIGNEE, person("alex")),
        (ESTIMATE, json!(0.1)),
    ];
    let change = w.change(&change).await;
    let saved = w.saved(&change).await;
    assert_eq!(saved.differs, Vec::<String>::new());
    assert_eq!((saved.refused, saved.is_unchecked), (Vec::new(), false));
    assert_eq!(saved.now[LABELS], json!(["good first issue", "tax"]));
    assert_eq!(saved.now[ESTIMATE], json!(0.1));
    assert_eq!(saved.now[ASSIGNEE], person("alex"));
    assert_eq!(saved.before[ASSIGNEE], person("lena"));
    assert_eq!(saved.before[TEXT], json!(BODY));
    w.get(|shop| {
        assert_eq!((&*shop.title, &*shop.body), ("Round all totals", "New"));
        assert_eq!(shop.labels, ["good first issue", "tax"]);
        assert_eq!(
            (&shop.people[..], &shop.points),
            (&["alex"][..], &json!(0.1))
        );
    });
    assert_eq!(w.sent(), 1);
}

#[tokio::test(start_paused = true)]
async fn fields_can_become_empty() {
    let w = World::new(Shop::default()).await;
    let change = [
        (TEXT, json!("")),
        (LABELS, json!([])),
        (ASSIGNEE, Value::Null),
        (ESTIMATE, Value::Null),
    ];
    let change = w.change(&change).await;
    let saved = w.saved(&change).await;
    assert_eq!(saved.differs, Vec::<String>::new());
    assert_eq!(saved.now[TEXT], Value::Null);
    w.get(|shop| {
        assert!(shop.body.is_empty() && shop.labels.is_empty() && shop.people.is_empty());
        assert!(shop.points.is_null());
    });
    // GitHub takes no empty number.
    let sent = w.last_sent();
    let question = sent["query"].as_str().expect("a question");
    assert!(question.contains("clearProjectV2ItemFieldValue"));
    assert!(sent["variables"].get("points").is_none(), "{sent}");
}

/// Others may have removed it from the repo's list, or can't have issues any more.
#[tokio::test(start_paused = true)]
async fn whoever_has_the_issue_has_a_name_in_the_form() {
    let shop = Shop {
        people: vec!["kim"],
        ..Shop::default()
    };
    let open = World::new(shop).await.open().await;
    assert_eq!(open.shown(ASSIGNEE, &person("kim")), "kim");
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_left_the_project_gets_no_estimate() {
    let w = World::new(Shop::default()).await;
    let change = [(ESTIMATE, json!(5.0)), (TITLE, json!("Mine"))];
    let change = w.change(&change).await;
    w.edit(|shop| shop.is_on_project = false);
    let why = w.refusal(&change).await;
    assert!(why.contains("isn't on the Project"), "{why}");
}

/// Each of them sends the user to another place.
#[tokio::test(start_paused = true)]
async fn an_estimate_without_a_place_says_what_is_in_the_way() {
    let denied = || {
        Reply::graph(
            &json!({"repositoryOwner": {"planningStatuses": null, "projectV2": null}}),
            &[("FORBIDDEN", "repositoryOwner.projectV2")],
        )
    };
    let gone = || {
        Reply::graph(
            &json!({"repositoryOwner": {"planningStatuses": null, "projectV2": null}}),
            &[("NOT_FOUND", "repositoryOwner.projectV2")],
        )
    };
    for (reply, reason) in [(denied(), "FORBIDDEN"), (gone(), "Not found")] {
        let w = World::new(Shop::default()).await;
        let change = w.change(&[(ESTIMATE, json!(5.0))]).await;
        w.edit(|shop| drop(shop.broken.insert("ProjectFields", reply)));
        let why = w.refusal(&change).await;
        let closed = "cruisectl can't read the Project now, so the estimate can't be saved. ";
        let github = why.strip_prefix(closed).unwrap_or_else(|| panic!("{why}"));
        assert!(github.contains(reason), "{why}");
    }

    let w = World::new(Shop::default()).await;
    let change = w.change(&[(ESTIMATE, json!(5.0))]).await;
    w.edit(|shop| shop.fields.clear());
    let why = w.refusal(&change).await;
    assert_eq!(why, "The Project has no field for estimates any more.");

    let w = World::with(Shop::default(), false).await;
    let why = w.refusal(&change).await;
    assert_eq!(
        why,
        "The settings name no Project any more, so this issue has no estimate."
    );
}

#[tokio::test(start_paused = true)]
async fn labels_that_are_there_are_not_sent() {
    let w = World::new(Shop::default()).await;
    // GitHub doesn't tell these apart.
    let change = w
        .change(&[(LABELS, json!(["Bug", "good first issue"]))])
        .await;
    assert_eq!(w.saved(&change).await.differs, Vec::<String>::new());
    // Somebody else adds the same one.
    let all = json!(["bug", "good first issue", "tax"]);
    let change = w.change(&[(LABELS, all.clone())]).await;
    w.edit(|shop| shop.labels.push("tax".into()));
    assert_eq!(w.saved(&change).await.now[LABELS], all);
    assert_eq!(w.sent(), 0);
}

/// Nobody can say to GitHub "only if it's still as I read it".
#[tokio::test(start_paused = true)]
async fn what_others_wrote_meanwhile_is_not_replaced() {
    let w = World::new(Shop::default()).await;
    let change = [(TITLE, json!("Mine")), (TEXT, json!("My text\n"))];
    let mut change = w.change(&change).await;
    w.edit(|shop| {
        shop.title = "Theirs".into();
        shop.write("lena", "Their text");
    });
    let conflicts = w.conflicts(&change).await;
    let [text, title] = &conflicts[..] else {
        panic!("{conflicts:?}")
    };
    assert_eq!(
        (&*title.field, &*title.theirs, &title.text),
        (TITLE, "Theirs", &None)
    );
    assert_eq!((&*text.field, &*text.theirs), (TEXT, "Their text"));
    let both = ("## Why\n\nSome totals are wrong.".into(), "My text".into());
    assert_eq!(text.text, Some(both));

    // Then the user has read it and wants to replace it.
    change.replaces = [&title, &text]
        .map(|it| (it.field.clone(), it.now.clone()))
        .into();
    w.edit(|shop| shop.write("lena", "Newer text"));
    assert_eq!(w.conflicts(&change).await.len(), 1);
    change.replaces.insert(TEXT.into(), json!("Newer text"));
    let saved = w.saved(&change).await;
    assert_eq!(saved.before[TITLE], "Theirs");
    w.get(|shop| assert_eq!((&*shop.title, &*shop.body), ("Mine", "My text")));
}

/// Another field of somebody else stays, and so do their labels.
#[tokio::test(start_paused = true)]
async fn other_changes_do_not_matter() {
    let w = World::new(Shop::default()).await;
    let change = [(LABELS, json!(["good first issue"]))];
    let change = w.change(&change).await;
    w.edit(|shop| {
        shop.title = "Theirs".into();
        shop.labels.push("tax".into());
    });
    let saved = w.saved(&change).await;
    assert_eq!(saved.now[LABELS], json!(["good first issue", "tax"]));
    assert_eq!(saved.differs, Vec::<String>::new());
    w.get(|shop| assert_eq!(shop.title, "Theirs"));

    // An undo must not mix with that.
    let mut undo = w.change(&[(LABELS, json!([]))]).await;
    undo.exact = true;
    w.edit(|shop| shop.labels.push("bug".into()));
    assert_eq!(w.conflicts(&undo).await[0].field, LABELS);
}

/// GitHub's page writes other line ends than its API gets.
#[tokio::test(start_paused = true)]
async fn line_ends_are_no_change() {
    let w = World::new(Shop::default()).await;
    let change = w.change(&[(TEXT, json!("My text\n"))]).await;
    w.edit(|shop| shop.body = shop.body.replace("\r\n", "\n").trim_end().into());
    w.saved(&change).await;
    // Both wrote the same.
    let change = w.change(&[(TITLE, json!("Same"))]).await;
    w.edit(|shop| shop.title = "Same".into());
    let sent = w.sent();
    let saved = w.saved(&change).await;
    assert_eq!((w.sent(), &saved.now[TITLE]), (sent, &json!("Same")));
}

#[tokio::test(start_paused = true)]
async fn a_label_has_to_be_there() {
    let w = World::new(Shop::default()).await;
    let change = w.change(&[(LABELS, json!(["bug", "typo"]))]).await;
    let why = w.refusal(&change).await;
    assert!(why.contains("shop/pay has no label typo"), "{why}");

    let many: Vec<_> = (0..21).map(|at| format!("l{at}")).collect();
    let change = w.change(&[(LABELS, json!(many))]).await;
    let why = w.refusal(&change).await;
    assert!(why.contains("at most 20 labels"), "{why}");

    // GitHub can say why it doesn't tell.
    let change = w.change(&[(LABELS, json!(["bug", "tax"]))]).await;
    let errors = vec![("FORBIDDEN", "repository.label0")];
    w.edit(|shop| drop(shop.errors.insert("IssueToEdit", errors)));
    assert!(!w.refusal(&change).await.contains("no label"));
}

#[tokio::test(start_paused = true)]
async fn another_issue_with_this_key_is_left_alone() {
    let w = World::new(Shop::default()).await;
    let change = w.change(&[(TITLE, json!("Mine"))]).await;
    w.edit(|shop| shop.id = "I_99");
    let why = w.refusal(&change).await;
    assert!(why.contains("another issue"), "{why}");
    w.edit(|shop| (shop.id, shop.repo) = ("I_12", "shop/web"));
    let why = w.refusal(&change).await;
    assert!(why.contains("shop/web#12 now"), "{why}");
    w.edit(|shop| shop.id = "");
    w.refusal(&change).await;
}

/// For example a repo that hides the labels: then nobody knows what the issue has.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_without_knowing_what_is_there() {
    let parts = ["labels", "assignees", "projectItems"];
    for (part, field) in parts.into_iter().zip([LABELS, ASSIGNEE, ESTIMATE]) {
        let w = World::new(Shop::default()).await;
        let after = if field == LABELS {
            json!([])
        } else {
            Value::Null
        };
        let change = w.change(&[(field, after)]).await;
        let path = format!("repository.issue.{part}").leak();
        let errors = vec![("FORBIDDEN", &*path)];
        w.edit(|shop| drop(shop.errors.insert("IssueToEdit", errors)));
        w.refusal(&change).await;
        assert!(w.issues.open_story(&key()).await.is_err(), "{part}");
    }
    let w = World::new(Shop::default()).await;
    let change = w.change(&[(LABELS, json!([]))]).await;
    w.edit(|shop| shop.hidden_labels = 1);
    w.refusal(&change).await;
    assert!(w.issues.open_story(&key()).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn what_github_refuses_is_named_and_the_rest_counts() {
    let w = World::new(Shop {
        refuses: vec!["estimate", "added"],
        ..Shop::default()
    })
    .await;
    let change = [
        (TITLE, json!("Mine")),
        (LABELS, json!(["bug", "good first issue", "tax"])),
        (ESTIMATE, json!(5.0)),
    ];
    let change = w.change(&change).await;
    let saved = w.saved(&change).await;
    let refused: Vec<_> = saved.refused.iter().map(|(id, _)| &**id).collect();
    assert_eq!(refused, [ESTIMATE, LABELS]);
    assert_eq!(saved.now, values(&[(TITLE, json!("Mine"))]));
    assert_eq!(saved.before.len(), 1);

    // If it takes nothing, nothing was saved.
    let change = w.change(&[(ESTIMATE, json!(5.0))]).await;
    let error = w.issues.edit_story(&change).await.expect_err("refused");
    assert!(is_sure(&error), "{error:?}");

    // One reason for each field, also if it takes two requests.
    w.edit(|shop| shop.refuses = vec!["added", "removed"]);
    let change = [
        (TITLE, json!("Mine again")),
        (LABELS, json!(["good first issue", "tax"])),
    ];
    let change = w.change(&change).await;
    let saved = w.saved(&change).await;
    let refused: Vec<_> = saved.refused.iter().map(|(id, _)| &**id).collect();
    assert_eq!(refused, [LABELS]);
}

/// Then a new look has to show it.
#[tokio::test(start_paused = true)]
async fn a_missing_answer_without_a_reason_is_not_a_refusal() {
    let w = World::new(Shop {
        refuses: vec!["estimate"],
        refusal: None,
        ..Shop::default()
    })
    .await;
    let change = [(ESTIMATE, json!(5.0)), (TITLE, json!("Mine"))];
    let change = w.change(&change).await;
    let error = w.issues.edit_story(&change).await.expect_err("no answer");
    assert!(!is_sure(&error), "{error:?}");

    // GitHub made the change and then didn't show what came out.
    let made = json!({"own": {"issue": null}});
    let hidden = Reply::graph(&made, &[("FORBIDDEN", "own.issue")]);
    w.edit(|shop| drop(shop.broken.insert("EditIssue", hidden)));
    let change = w.change(&[(TITLE, json!("Mine too"))]).await;
    let error = w.issues.edit_story(&change).await.expect_err("no answer");
    assert!(!is_sure(&error), "{error:?}");
}

/// Half of the labels is neither the old nor the new state.
#[tokio::test(start_paused = true)]
async fn labels_that_changed_only_in_part_are_named() {
    let w = World::new(Shop {
        refuses: vec!["added"],
        ..Shop::default()
    })
    .await;
    let change = w
        .change(&[(LABELS, json!(["good first issue", "tax"]))])
        .await;
    let saved = w.saved(&change).await;
    assert_eq!(saved.now[LABELS], json!(["good first issue"]));
    assert_eq!(saved.differs, [LABELS]);
    assert_eq!(saved.before[LABELS], json!(["bug", "good first issue"]));
}

/// GitHub drops people without an error if they may not have the issue any more.
#[tokio::test(start_paused = true)]
async fn what_github_has_otherwise_is_named() {
    let w = World::new(Shop::default()).await;
    let change = [
        (ASSIGNEE, json!({"accountId": "U_gone"})),
        (TITLE, json!("Mine")),
    ];
    let change = w.change(&change).await;
    let saved = w.saved(&change).await;
    assert_eq!(saved.differs, [ASSIGNEE]);
    assert_eq!(saved.now[ASSIGNEE], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn a_text_of_somebody_else_at_the_same_moment_is_shown() {
    let w = World::new(Shop {
        before_change: Some(|shop| shop.write("lena", "Their text")),
        ..Shop::default()
    })
    .await;
    let change = w.change(&[(TEXT, json!("My text\n"))]).await;
    let saved = w.saved(&change).await;
    let [replaced] = &saved.replaced[..] else {
        panic!("{saved:?}")
    };
    let is = (&*replaced.field, &*replaced.who, &*replaced.text);
    assert_eq!(is, (TEXT, "lena", "Their text"));

    // One that came later replaced ours, which isn't the same.
    w.edit(|shop| {
        shop.before_change = None;
        shop.after_change = Some(|shop| shop.write("lena", "Later"));
    });
    let change = w.change(&[(TEXT, json!("My other text\n"))]).await;
    let saved = w.saved(&change).await;
    assert_eq!((saved.replaced, saved.is_unchecked), (Vec::new(), false));
}

/// Somebody can delete a version. That is no empty text.
#[tokio::test(start_paused = true)]
async fn a_version_without_its_text_is_not_called_empty() {
    let w = World::new(Shop {
        before_change: Some(|shop| shop.write("lena", "Their text")),
        hidden_versions: 2,
        ..Shop::default()
    })
    .await;
    let change = w.change(&[(TEXT, json!("My text\n"))]).await;
    let saved = w.saved(&change).await;
    assert_eq!((saved.replaced, saved.is_unchecked), (Vec::new(), true));
}

#[tokio::test(start_paused = true)]
async fn an_unknown_history_is_not_called_fine() {
    let denied = |shop: &mut Shop| {
        let errors = vec![("FORBIDDEN", "repository.issue.userContentEdits")];
        shop.errors.insert("IssueToEdit", errors);
    };
    let broken = |shop: &mut Shop| {
        let reply = Reply::says(502, "Bad gateway");
        shop.broken.insert("IssueToEdit", reply);
    };
    let late = |shop: &mut Shop| shop.edits.clear();
    let mine = |shop: &mut Shop| shop.write("alex", "From another window");
    let acts: [Act; 4] = [denied, broken, late, mine];
    for act in acts {
        let w = World::new(Shop::default()).await;
        let change = w.change(&[(TEXT, json!("My text\n"))]).await;
        w.edit(|shop| shop.after_change = Some(act));
        let saved = w.saved(&change).await;
        assert!(saved.is_unchecked, "{saved:?}");
        assert_eq!(saved.now[TEXT], "My text");
    }
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_is_looked_up() {
    let w = World::new(Shop::default()).await;
    let change = [
        (TITLE, json!("Mine")),
        (TEXT, json!("My text\n")),
        (LABELS, json!(["tax"])),
        (ASSIGNEE, person("alex")),
        (ESTIMATE, json!(5.0)),
    ];
    let mut change = w.change(&change).await;
    change.mark = w.issues.history_mark(&key()).await.expect("a mark");
    assert!(change.mark.is_some());

    let landed = w.issues.find_change(&change).await.expect("a look");
    assert_eq!((landed.missing.len(), landed.there.len()), (5, 0));

    w.edit(|shop| shop.is_lost = true);
    let error = w.issues.edit_story(&change).await.expect_err("no answer");
    assert!(!is_sure(&error), "{error:?}");
    let landed = w.issues.find_change(&change).await.expect("a look");
    assert_eq!((landed.there.len(), landed.missing.len()), (5, 0));
    assert_eq!((landed.is_unchecked, landed.replaced), (false, Vec::new()));
    assert_eq!(landed.now[TITLE], "Mine");

    w.edit(|shop| {
        shop.title = "Theirs".into();
        shop.points = json!(8.0);
        shop.labels.push("bug".into());
        shop.write("lena", "Their text");
    });
    let landed = w.issues.find_change(&change).await.expect("a look");
    assert_eq!(landed.other, [TEXT, ESTIMATE, TITLE]);
    assert_eq!(landed.missing, [LABELS]);
    assert_eq!(landed.there, [ASSIGNEE]);
    assert_eq!(w.sent(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_can_hide_a_text_of_somebody_else() {
    let w = World::new(Shop::default()).await;
    let mut change = w.change(&[(TEXT, json!("My text\n"))]).await;
    change.mark = w.issues.history_mark(&key()).await.expect("a mark");
    w.edit(|shop| {
        shop.is_lost = true;
        shop.before_change = Some(|shop| shop.write("lena", "Their text"));
    });
    w.issues.edit_story(&change).await.expect_err("no answer");
    let landed = w.issues.find_change(&change).await.expect("a look");
    assert_eq!(landed.replaced[0].text, "Their text");
    change.mark = None;
    let landed = w.issues.find_change(&change).await.expect("a look");
    assert!(landed.is_unchecked);
}

/// Otherwise the change would stay unclear for good, and nobody could throw it away.
#[tokio::test(start_paused = true)]
async fn a_lost_answer_is_looked_up_wherever_the_issue_is_now() {
    let w = World::new(Shop::default()).await;
    let change = [(TITLE, json!("Mine")), (ESTIMATE, json!(5.0))];
    let change = w.change(&change).await;
    w.edit(|shop| shop.is_lost = true);
    w.issues.edit_story(&change).await.expect_err("no answer");

    // GitHub leads from the old name of a repo to the new one.
    w.edit(|shop| shop.repo = "shop/payments");
    let landed = w.issues.find_change(&change).await.expect("a look");
    assert_eq!(landed.there, [ESTIMATE, TITLE]);

    // Nobody can say any more what the estimate was, but the title is there.
    let without_estimate = async || {
        let landed = w.issues.find_change(&change).await.expect("a look");
        assert_eq!(
            (landed.there, landed.missing),
            (vec![TITLE.into()], vec![ESTIMATE.into()])
        );
        assert_eq!(landed.now.get(ESTIMATE), None);
    };
    let closed = Reply::graph(
        &json!({"repositoryOwner": {"planningStatuses": null, "projectV2": null}}),
        &[("FORBIDDEN", "repositoryOwner.projectV2")],
    );
    w.edit(|shop| drop(shop.broken.insert("ProjectFields", closed)));
    without_estimate().await;
    w.edit(|shop| shop.broken.clear());
    w.edit(|shop| shop.is_on_project = false);
    without_estimate().await;

    // From here on, no look can tell any more.
    w.edit(|shop| shop.id = "I_99");
    let landed = w.issues.find_change(&change).await.expect("a look");
    let other = "shop/pay#12 is another issue on GitHub now, so nobody can tell what became of \
                 the change.";
    let gone = |why: &str| Landed {
        gone: Some(why.into()),
        ..Landed::default()
    };
    assert_eq!(landed, gone(other));

    let reply = Reply::graph(
        &json!({"repository": {"isArchived": false, "issue": null}}),
        &[("NOT_FOUND", "repository.issue")],
    );
    w.edit(|shop| drop(shop.broken.insert("IssueToEdit", reply)));
    let landed = w.issues.find_change(&change).await.expect("a look");
    let deleted = "shop/pay#12 isn't on GitHub any more, or your login may not see it, so nobody \
                   can tell what became of the change.";
    assert_eq!(landed, gone(deleted));

    // This says nothing about the issue.
    let reply = Reply::says(502, "Bad gateway");
    w.edit(|shop| drop(shop.broken.insert("IssueToEdit", reply)));
    w.issues.find_change(&change).await.expect_err("no answer");
}

/// Our own change is there, whatever else the issue has.
#[tokio::test(start_paused = true)]
async fn a_label_of_somebody_else_does_not_hide_ours() {
    let w = World::new(Shop::default()).await;
    let ours = json!(["bug", "good first issue", "tax"]);
    let change = w.change(&[(LABELS, ours)]).await;
    w.edit(|shop| shop.is_lost = true);
    w.issues.edit_story(&change).await.expect_err("no answer");
    w.edit(|shop| shop.labels.push("theirs".into()));
    let landed = w.issues.find_change(&change).await.expect("a look");
    assert_eq!(landed.there, [LABELS]);
}

/// GitHub refuses each question that names a field of Projects, if the login has no right for
/// them, whether it needs that field or not.
#[tokio::test(start_paused = true)]
async fn without_an_estimate_nothing_names_projects() {
    let w = World::with(Shop::default(), false).await;
    let mut change = w
        .change(&[(TITLE, json!("Mine")), (TEXT, json!("Mine\n"))])
        .await;
    change.mark = w.issues.history_mark(&key()).await.expect("a mark");
    w.saved(&change).await;
    w.issues.find_change(&change).await.expect("a look");
    let named = |w: &World| {
        let all = w.asked().into_iter().filter(|seen| {
            let body = seen.json();
            let text = body["query"].as_str().expect("a text").to_lowercase();
            text.contains("project")
        });
        all.filter_map(|seen| seen.operation()).collect::<Vec<_>>()
    };
    assert_eq!(named(&w), [""; 0]);
    assert!(!w.asked().is_empty());

    // The Project has no such field, and only the question for its fields is about it.
    let w = World::new(Shop {
        fields: Vec::new(),
        ..Shop::default()
    })
    .await;
    w.open().await;
    assert_eq!(named(&w), ["ProjectFields"]);
}

/// An undo brings all of them back.
#[tokio::test(start_paused = true)]
async fn several_people_come_back() {
    let w = World::new(Shop::default()).await;
    let mut change = w.change(&[(ASSIGNEE, person("alex"))]).await;
    w.edit(|shop| shop.people = vec!["kim", "lena"]);
    let conflicts = w.conflicts(&change).await;
    change.replaces = values(&[(ASSIGNEE, conflicts[0].now.clone())]);
    let saved = w.saved(&change).await;
    assert_eq!(w.get(|shop| shop.people.clone()), ["alex"]);

    let undo = StoryChange {
        before: saved.now,
        after: saved.before,
        replaces: StoryValues::new(),
        exact: true,
        ..change
    };
    let undone = w.saved(&undo).await;

    // GitHub gives them in another order.
    assert_eq!(w.get(|shop| shop.people.clone()), ["lena", "kim"]);
    assert_eq!(undone.differs, [""; 0]);
}

/// Everything else can still be changed.
#[tokio::test(start_paused = true)]
async fn an_issue_opens_without_the_list_of_people() {
    let w = World::new(Shop::default()).await;
    let broken = Reply::says(502, "Bad gateway");
    w.edit(|shop| drop(shop.broken.insert("IssueForm", broken)));
    let open = w.open().await;
    let why = "GitHub didn't give the people who can get this issue. Open the form again later, \
               or change it on GitHub.";
    assert_eq!(open.locked, [(ASSIGNEE.into(), why.into())].into());
    assert_eq!(open.notes, [why, TELLS]);
    assert_eq!(open.shown(ASSIGNEE, &person("lena")), "lena");
}

/// After that, what was read may not be true any more.
#[tokio::test(start_paused = true)]
async fn a_slow_github_gets_nothing() {
    let w = World::new(Shop::default()).await;
    let change = w.change(&[(TITLE, json!("Mine"))]).await;
    w.edit(|shop| shop.takes = Duration::from_secs(9));
    let start = tokio::time::Instant::now();
    w.refusal(&change).await;
    assert!(
        start.elapsed() < Duration::from_secs(15),
        "{:?}",
        start.elapsed()
    );
}
