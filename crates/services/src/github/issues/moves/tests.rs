//! Moves against a GitHub with one issue. Time is paused.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use crate::domain::{IssueId, Status, StatusId, StoryKey};
use crate::github::fake::{Data, Fake, GitHubReply, Reply, Seen};
use crate::github::issues::Issues;
use crate::github::issues::tests::{all_statuses, planning, questions, with};
use crate::github::tests::start;
use crate::ports::{CHANGE_LIMIT, IssueClosed, Jira, PortError, StatusMove};

/// What GitHub has. Its answers and changes follow from that.
pub(super) struct Shop {
    pub(super) repo: &'static str,
    pub(super) is_open: bool,
    pub(super) reason: Option<&'static str>,
    pub(super) status: Option<&'static str>,
    /// Those of the repo. `None` without the preview.
    pub(super) statuses: Option<Vec<Value>>,
    /// Whether GitHub doesn't even know the fields of the preview.
    pub(super) is_old: bool,
    pub(super) choice: Option<(&'static str, &'static str)>,
    /// The field of the Project, if it has one.
    pub(super) field: Option<&'static str>,
    /// The Projects that have the issue. `null` for one that the login may not see.
    pub(super) projects: Vec<Option<&'static str>>,
    pub(super) more_projects: usize,
    /// Errors as pairs of type and path, beside the answer to where the issue is.
    pub(super) errors: Vec<(&'static str, &'static str)>,
    pub(super) broken_project: Option<Reply>,
    pub(super) broken_issue: Option<Reply>,
    /// The answer to every change, which isn't made then.
    pub(super) refusal: Option<Reply>,
    /// What each change answers after it was made.
    pub(super) lost: Option<Reply>,
    /// How long each question takes.
    pub(super) takes: Duration,
    /// When an open choice opens the issue again, if the Project shares its statuses.
    pub(super) opens_after: Option<Duration>,
    pub(super) opens_at: Option<Instant>,
    /// Whether a change of the Project says nothing about the issue.
    pub(super) is_silent: bool,
    /// The answer to the look after a change.
    pub(super) broken_look: Option<Reply>,
    /// Whether the login may change the Project, and the status of the issue. `None` if
    /// GitHub doesn't say it.
    pub(super) may_change: [Option<bool>; 2],
    /// A field of the preview that GitHub doesn't know, although it has the others.
    pub(super) lacks: Option<&'static str>,
}

impl Default for Shop {
    fn default() -> Self {
        Self {
            repo: "shop/pay",
            is_open: true,
            reason: None,
            status: None,
            statuses: Some(all_statuses()),
            is_old: false,
            choice: None,
            field: None,
            projects: Vec::new(),
            more_projects: 0,
            errors: Vec::new(),
            broken_project: None,
            broken_issue: None,
            refusal: None,
            lost: None,
            takes: Duration::ZERO,
            opens_after: None,
            opens_at: None,
            is_silent: false,
            broken_look: None,
            may_change: [Some(true); 2],
            lacks: None,
        }
    }
}

impl Shop {
    fn status_of(&self) -> Value {
        let all = self.statuses.iter().flatten();
        let mut all = all.filter(|status| self.status.is_some_and(|id| status["id"] == *id));
        all.next().cloned().unwrap_or(Value::Null)
    }

    fn issue(&self) -> Value {
        json!({
            "state": if self.is_open { "OPEN" } else { "CLOSED" },
            "stateReason": self.reason,
            "status": self.status_of(),
        })
    }

    fn fields(&self) -> Reply {
        if let Some(reply) = &self.broken_project {
            return reply.clone();
        }
        let options = json!([
            {"id": "O1", "name": "Todo"},
            {"id": "O2", "name": "In progress\u{1b}"},
            {"id": "O3", "name": "Done"},
        ]);
        let field = |name| json!({"id": "F_status", "name": name, "dataType": "SINGLE_SELECT", "options": options});
        let fields: Vec<_> = self.field.map(field).into_iter().collect();
        let project = json!({
            "id": "PVT_7", "viewerCanUpdate": self.may_change[0], "fields": {"nodes": fields},
        });
        let statuses = self.statuses.as_ref().map(|all| json!({"nodes": all}));
        let owner = json!({"planningStatuses": statuses, "projectV2": project});
        Reply::graph(&json!({"repositoryOwner": owner}), &[])
    }

    fn place(&self, asked: &Value, question: &str) -> Reply {
        assert_eq!(asked["id"], "I_12");
        if self.is_old && question.contains("planningStatuses") {
            let message = "Field 'planningStatuses' doesn't exist on type 'Repository'";
            return Reply::json(200, &json!({"errors": [{"message": message}]}));
        }
        if let Some(reply) = &self.broken_issue {
            return reply.clone();
        }
        let statuses = self.statuses.as_ref().map(|all| json!({"nodes": all}));
        let mut issue = with(
            self.issue(),
            &json!({
                "number": 12,
                "repository": {"nameWithOwner": self.repo, "planningStatuses": statuses},
            }),
        );
        if question.contains("projectItems") {
            assert_eq!(asked["field"].as_str(), self.field);
            assert!(question.contains("includeArchived: false"));
            let choice = self
                .choice
                .map(|(id, name)| json!({"optionId": id, "name": name}));
            let item = |id: Option<&str>| {
                let id = id?;
                let project = json!({"id": id});
                let choice = choice.as_ref().filter(|_| id == "PVT_7");
                Some(json!({"id": format!("PVTI_{id}"), "project": project, "choice": choice}))
            };
            let nodes: Vec<_> = self.projects.iter().copied().map(item).collect();
            let total = nodes.len() + self.more_projects;
            issue["projectItems"] = json!({"totalCount": total, "nodes": nodes});
        }
        Reply::graph(&json!({"node": issue}), &self.errors)
    }

    fn change(&mut self, change: impl FnOnce(&mut Self) -> Value) -> Reply {
        if let Some(reply) = &self.refusal {
            return reply.clone();
        }
        let made = change(self);
        let answer = Reply::json(200, &json!({"data": {"made": made}}));
        self.lost.clone().unwrap_or(answer)
    }

    fn open_in_time(&mut self) {
        self.is_open |= self.opens_at.is_some_and(|at| at <= Instant::now());
    }

    fn state_after(&mut self, asked: &Value) -> Reply {
        assert_eq!(asked["id"], "I_12");
        self.open_in_time();
        let state = self.issue()["state"].take();
        let answer = Reply::graph(&json!({"node": {"state": state}}), &[]);
        self.broken_look.clone().unwrap_or(answer)
    }

    fn set_status(&mut self, asked: &Value) -> Reply {
        assert_eq!(asked["issue"], "I_12");
        self.change(|shop| {
            let mut all = shop.statuses.iter().flatten();
            let to = all.find(|status| status["id"] == asked["status"]);
            let to = to.expect("a status of this repo").clone();
            shop.is_open = to["category"]["state"] == "OPEN";
            shop.status = Some(leak(&to["id"]));
            json!({"issue": shop.issue()})
        })
    }

    fn close(&mut self, asked: &Value) -> Reply {
        assert_eq!(asked["issue"], "I_12");
        self.change(|shop| {
            shop.is_open = false;
            shop.reason = Some(leak(&asked["reason"]));
            let key = asked["reason"].as_str().unwrap_or_default().to_lowercase();
            let mut all = shop.statuses.iter().flatten();
            let fits = all.find(|status| status["category"]["key"] == *key);
            shop.status = fits.map(|status| leak(&status["id"]));
            json!({"issue": shop.issue()})
        })
    }

    fn reopen(&mut self, asked: &Value) -> Reply {
        assert_eq!(asked["issue"], "I_12");
        self.change(|shop| {
            shop.is_open = true;
            shop.reason = Some("REOPENED");
            json!({"issue": shop.issue()})
        })
    }

    fn choose(&mut self, asked: &Value) -> Reply {
        let id = asked["choice"].as_str().unwrap_or_default();
        let at = json!({"project": "PVT_7", "item": "PVTI_PVT_7", "field": "F_status"});
        for (name, id) in at.as_object().expect("an object") {
            assert_eq!(asked[name], *id);
        }
        self.change(|shop| {
            let all = [("O1", "Todo"), ("O2", "In progress"), ("O3", "Done")];
            shop.choice = all.into_iter().find(|(known, _)| *known == id);
            let opens_after = shop.opens_after.filter(|_| id != "O3");
            shop.opens_at = opens_after.map(|after| Instant::now() + after);
            shop.open_in_time();
            let state = shop.issue()["state"].take();
            let content = (!shop.is_silent).then(|| json!({"state": state}));
            json!({"projectV2Item": {"id": "PVTI_PVT_7", "content": content}})
        })
    }
}

/// There is no other issue.
fn which(shop: &Shop, asked: &Value, question: &str) -> Reply {
    let field = "viewerCanSetStatus";
    if question.contains(field) && (shop.is_old || shop.lacks == Some(field)) {
        let message = "Field 'viewerCanSetStatus' doesn't exist on type 'Issue'";
        return Reply::json(200, &json!({"errors": [{"message": message}]}));
    }
    let issue = |issue: Value| json!({"repository": {"issue": issue}});
    if *asked == json!({"owner": "shop", "name": "pay", "number": 12}) {
        return Reply::graph(
            &issue(json!({"id": "I_12", "viewerCanSetStatus": shop.may_change[1]})),
            &[],
        );
    }
    Reply::graph(&issue(Value::Null), &[("NOT_FOUND", "repository.issue")])
}

fn leak(value: &Value) -> &'static str {
    value.as_str().expect("a text").to_string().leak()
}

const QUESTIONS: [&str; 5] = [
    "WhichIssue",
    "ProjectFields",
    "WhereIs",
    "WhereOnProject",
    "StateAfter",
];

type Change = fn(&mut Shop, &Value) -> Reply;

pub(super) struct World {
    pub(super) fake: Fake,
    pub(super) shop: Arc<Mutex<Shop>>,
    pub(super) issues: Issues,
}

impl World {
    pub(super) async fn new(shop: Shop) -> Self {
        Self::with(shop, None).await
    }

    /// The Project `shop/7` with the issue, which has this choice there.
    pub(super) async fn on_project(
        choice: Option<(&'static str, &'static str)>,
        shop: Shop,
    ) -> Self {
        let shop = Shop {
            choice,
            field: Some("Status "),
            projects: vec![Some("PVT_1"), None, Some("PVT_7")],
            ..shop
        };
        Self::with(shop, Some("shop/7")).await
    }

    pub(super) async fn with(shop: Shop, project: Option<&str>) -> Self {
        let shop = Arc::new(Mutex::new(shop));
        let all = (shop.clone(), shop.clone(), shop.clone());
        let asked_for = shop.clone();
        let mut data = Data::default()
            .person("ghp_made-up-by-alex", 101, "alex")
            .answers_text("WhichIssue", move |asked, question| {
                which(&asked_for.lock().expect("lock"), asked, question)
            })
            .answers("ProjectFields", move |_| {
                all.0.lock().expect("lock").fields()
            })
            .answers_text("WhereIs", move |asked, question| {
                let shop = all.1.lock().expect("lock");
                shop.place(asked, question).after(shop.takes)
            })
            .answers_text("WhereOnProject", move |asked, question| {
                let shop = all.2.lock().expect("lock");
                shop.place(asked, question).after(shop.takes)
            });
        let changes: [(&str, Change); 6] = [
            ("SetStatus", Shop::set_status),
            ("Close", Shop::close),
            ("Reopen", Shop::reopen),
            ("Choose", Shop::choose),
            ("Clear", Shop::choose),
            ("StateAfter", Shop::state_after),
        ];
        for (name, change) in changes {
            let shop = shop.clone();
            data = data.answers_text(name, move |asked, question| {
                let has_status = question.contains("status {");
                let mut shop = shop.lock().expect("lock");
                assert!(!(has_status && shop.is_old), "{question}");
                change(&mut shop, asked).changed(|body: &mut Value| {
                    let issue = body.pointer_mut("/data/made/issue");
                    let issue = issue.and_then(Value::as_object_mut);
                    if let Some(issue) = issue.filter(|_| !has_status) {
                        issue.remove("status");
                    }
                })
            });
        }
        let (fake, client) = start(data).await;
        let mut issues = Issues::new(client, vec!["shop/pay".into()]);
        if let Some(project) = project {
            issues = issues.with_project(project.into());
        }
        Self { fake, shop, issues }
    }

    async fn go(&self, from: &str, to: &[&str]) -> Result<(String, String), PortError> {
        let change = StatusMove {
            id: IssueId("I_12".into()),
            key: StoryKey("shop/pay#12".into()),
            expected: StatusId(from.into()),
            to: to.iter().map(|id| StatusId((*id).into())).collect(),
            via: None,
            fields: Vec::new(),
        };
        let now = self.issues.move_story(&change).await?;
        let Status { id, name } = now.status;
        Ok((id.0, name))
    }

    async fn refusal(&self, from: &str, to: &[&str]) -> String {
        match self.go(from, to).await {
            Err(PortError::Refused(why) | PortError::NotSent(why)) => why,
            other => panic!("not refused: {other:?}"),
        }
    }

    /// Why this can't work, also not later.
    async fn never(&self, from: &str, to: &[&str]) -> String {
        match self.go(from, to).await {
            Err(PortError::Never(why)) => why,
            other => panic!("it may work later: {other:?}"),
        }
    }

    /// The names of the changes so far.
    pub(super) fn changes(&self) -> Vec<String> {
        let all = questions(&self.fake);
        let mut names: Vec<_> = all.iter().filter_map(Seen::operation).collect();
        names.retain(|name| !QUESTIONS.contains(&&**name));
        names
    }
}

fn at(id: &str, name: &str) -> (String, String) {
    (id.into(), name.into())
}

const BACKLOG: [&str; 4] = ["S1", "no-status", "open", "unread"];
const DONE: [&str; 5] = ["S5", "S6", "closed", "not-planned", "duplicate"];
/// The columns of the Project.
const NO_CHOICE: [&str; 3] = ["project:no-status", "project:open", "project:unread"];
const LAST: [&str; 4] = [
    "project:O3",
    "project:closed",
    "project:not-planned",
    "project:duplicate",
];

#[tokio::test(start_paused = true)]
async fn an_issue_gets_the_status_of_its_new_column() {
    for (from, before, to, after) in [
        ("no-status", None, &["S3"][..], ("S3", "In progress")),
        ("S2", Some("S2"), &DONE, ("S5", "Done")),
        ("S3", Some("S3"), &BACKLOG, ("S1", "Backlog")),
        ("S3", Some("S3"), &["T3", "S4"], ("S4", "In review")),
    ] {
        let status = before;
        let world = World::new(Shop {
            status,
            ..Shop::default()
        })
        .await;
        assert_eq!(world.go(from, to).await, Ok(at(after.0, after.1)), "{to:?}");
        assert_eq!(world.changes(), ["SetStatus"]);
    }
}

/// Without statuses of GitHub's own, that is all there is to change.
#[tokio::test(start_paused = true)]
async fn an_issue_without_statuses_is_closed_and_reopened() {
    for (statuses, is_old, was) in [
        (None, false, ("open", "Open")),
        (None, true, ("open", "Open")),
        (Some(Vec::new()), false, ("no-status", "No status")),
    ] {
        let world = World::new(Shop {
            statuses,
            is_old,
            ..Shop::default()
        })
        .await;
        let closed = ["closed", "not-planned", "duplicate"];
        assert_eq!(world.go(was.0, &closed).await, Ok(at("closed", "Closed")));
        assert_eq!(world.shop.lock().expect("lock").reason, Some("COMPLETED"));

        let open = ["no-status", "open", "unread"];
        assert_eq!(world.go("closed", &open).await, Ok(at(was.0, was.1)));
        assert_eq!(world.changes(), ["Close", "Reopen"]);

        let not_planned = world.go(was.0, &["not-planned"]).await;
        assert_eq!(not_planned, Ok(at("not-planned", "Not planned")));
    }
}

#[tokio::test(start_paused = true)]
async fn on_a_project_its_own_choice_counts() {
    let world = World::on_project(Some(("O1", "Todo")), Shop::default()).await;
    assert_eq!(
        world.go("project:O1", &["project:O2"]).await,
        Ok(at("project:O2", "In progress"))
    );
    assert_eq!(
        world.go("project:O2", &LAST).await,
        Ok(at("project:O3", "Done"))
    );
    assert_eq!(
        world.go("project:O3", &NO_CHOICE).await,
        Ok(at("project:no-status", "No status"))
    );
    assert_eq!(world.changes(), ["Choose", "Choose", "Clear"]);
    assert!(world.shop.lock().expect("lock").is_open);
    assert_eq!(world.shop.lock().expect("lock").status, None);
}

/// Such as with the undo of a move.
#[tokio::test(start_paused = true)]
async fn a_closed_issue_without_a_choice_goes_back_to_where_it_was() {
    let shop = Shop {
        is_open: false,
        reason: Some("COMPLETED"),
        ..Shop::default()
    };
    let world = World::on_project(None, shop).await;
    assert_eq!(
        world.go("project:closed", &["project:O2"]).await,
        Ok(at("project:O2", "In progress"))
    );
    assert_eq!(
        world.go("project:O2", &["project:closed"]).await,
        Ok(at("project:closed", "Closed"))
    );
}

/// It would stand among those that are done, which nobody asked for.
#[tokio::test(start_paused = true)]
async fn a_closed_issue_keeps_its_choice_if_it_would_land_elsewhere() {
    let shop = Shop {
        is_open: false,
        ..Shop::default()
    };
    let world = World::on_project(Some(("O2", "In progress")), shop).await;
    let why = world.refusal("project:O2", &NO_CHOICE).await;
    assert!(why.contains("is closed"), "{why}");
    assert_eq!(world.changes(), [""; 0]);
}

/// Then the board has the statuses of the issues.
#[tokio::test(start_paused = true)]
async fn a_project_without_a_status_leaves_that_to_the_issue() {
    let shop = Shop {
        status: Some("S2"),
        ..Shop::default()
    };
    let world = World::with(shop, Some("shop/7")).await;
    assert_eq!(world.go("S2", &["S3"]).await, Ok(at("S3", "In progress")));
}

/// Its board shows the issues of the repos then, so nobody has to ask for the Project.
#[tokio::test(start_paused = true)]
async fn a_move_on_the_board_of_the_repos_leaves_the_project_alone() {
    for broken in [
        Reply::graph(&json!({"repositoryOwner": null}), &[]),
        Reply::text(502, ""),
    ] {
        let shop = Shop {
            status: Some("S2"),
            broken_project: Some(broken),
            ..Shop::default()
        };
        let world = World::with(shop, Some("shop/7")).await;
        assert_eq!(world.go("S2", &["S3"]).await, Ok(at("S3", "In progress")));
        let mut all = questions(&world.fake).into_iter();
        // A login without a right for Projects may not even name them.
        let is_about = |seen: Seen| seen.json()["query"].to_string().contains("roject");
        assert!(!all.any(is_about));
    }
}

/// The board still shows the Project for a while, and the last column also has what is
/// closed. Closing the issue itself would tell everybody who follows it.
#[tokio::test(start_paused = true)]
async fn a_card_of_a_project_that_is_gone_never_changes_the_issue() {
    let place = json!(["repositoryOwner", "projectV2"]);
    let denied = |error: Value| {
        let data = json!({"repositoryOwner": {"projectV2": null}});
        Reply::json(200, &json!({"data": data, "errors": [error]}))
    };
    let sso = json!({
        "type": "FORBIDDEN",
        "path": place,
        "message": "Resource protected by organization SAML enforcement.",
        "extensions": {"saml_failure": true},
    });
    let gone = json!({"type": "NOT_FOUND", "path": place, "message": "Could not resolve"});
    let first = [&["project:O1"], &NO_CHOICE[..]].concat();
    for (broken, says) in [
        (Some(denied(sso)), "The Project shop/7 can't be read: "),
        (Some(denied(gone)), "The Project shop/7 can't be read: "),
        (None, "has no field \"Status\""),
    ] {
        for (is_open, statuses) in [
            (true, None),
            (true, Some(all_statuses())),
            (false, None),
            (false, Some(all_statuses())),
        ] {
            let shop = Shop {
                is_open,
                statuses,
                broken_project: broken.clone(),
                ..Shop::default()
            };
            let world = World::on_project(None, shop).await;
            world.shop.lock().expect("lock").field = None;
            let (from, to) = if is_open {
                ("project:no-status", &LAST[..])
            } else {
                ("project:closed", &first[..])
            };
            for from in [from, "project:O2"] {
                let why = world.refusal(from, to).await;
                assert!(why.contains(says), "{why}");
                assert!(why.contains("Sync to see"), "{why}");
            }
            assert_eq!(world.changes(), [""; 0]);
        }
    }
    let world = World::new(Shop::default()).await;
    let why = world.refusal("project:no-status", &LAST).await;
    assert!(why.contains("isn't in your settings"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn a_project_that_can_not_be_read_right_now_moves_nothing() {
    let shop = Shop {
        broken_project: Some(Reply::text(502, "")),
        ..Shop::default()
    };
    let world = World::on_project(None, shop).await;
    let moved = world.go("project:no-status", &LAST).await;
    assert!(matches!(moved, Err(PortError::NotSent(_))), "{moved:?}");
    assert_eq!(world.changes(), [""; 0]);
}

/// Such as with the undo of a move that opened it.
#[tokio::test(start_paused = true)]
async fn a_closed_issue_has_the_status_that_github_gives_it() {
    let todo = || Shop {
        status: Some("S2"),
        ..Shop::default()
    };
    let world = World::new(todo()).await;
    assert_eq!(world.go("S2", &["closed"]).await, Ok(at("S5", "Done")));
    let world = World::new(todo()).await;
    let moved = world.go("S2", &["not-planned"]).await;
    assert_eq!(moved, Ok(at("S6", "Not planned")));
    assert_eq!(world.changes(), ["Close"]);

    // GitHub closed it, and kept the rest to itself.
    let made = json!({"issue": {"state": "CLOSED", "stateReason": "COMPLETED", "status": null}});
    let hidden = Reply::graph(
        &json!({"made": made}),
        &[("FORBIDDEN", "made.issue.status")],
    );
    let world = World::new(Shop {
        lost: Some(hidden),
        ..todo()
    })
    .await;
    let moved = world.go("S2", &["closed"]).await;
    assert!(matches!(moved, Err(PortError::NoAnswer(_))), "{moved:?}");
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_somebody_else_moved_stays_there() {
    let shop = || Shop {
        status: Some("S4"),
        ..Shop::default()
    };
    let own = World::new(shop()).await;
    let theirs = |now: &str| Err(PortError::Changed { now: now.into() });
    assert_eq!(own.go("S2", &["S3"]).await, theirs("In review"));
    // Whoever undoes a move must not take back what somebody else did.
    assert_eq!(own.go("S2", &["S4"]).await, theirs("In review"));
    assert_eq!(own.changes(), [""; 0]);

    let project = World::on_project(Some(("O2", "In progress")), shop()).await;
    assert_eq!(
        project.go("project:O1", &["project:O3"]).await,
        theirs("In progress")
    );
    assert_eq!(project.changes(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_is_there_already_stays() {
    let shop = Shop {
        status: Some("S6"),
        is_open: false,
        ..Shop::default()
    };
    let world = World::new(shop).await;
    assert_eq!(world.go("S6", &DONE).await, Ok(at("S6", "Not planned")));
    let world = World::on_project(None, Shop::default()).await;
    let stays = world.go("project:no-status", &NO_CHOICE).await;
    assert_eq!(stays, Ok(at("project:no-status", "No status")));
    assert_eq!(world.changes(), [""; 0]);
    let world = World::new(Shop {
        statuses: None,
        ..Shop::default()
    })
    .await;
    let stays = world.go("open", &["no-status"]).await;
    assert_eq!(stays, Ok(at("open", "Open")));
    assert_eq!(world.changes(), [""; 0]);
}

/// Whether one of its repos has statuses decides which of the two the board shows.
#[tokio::test(start_paused = true)]
async fn an_open_issue_without_a_status_is_the_same_by_both_names() {
    let world = World::new(Shop::default()).await;
    assert_eq!(world.go("open", &["S3"]).await, Ok(at("S3", "In progress")));
    let world = World::new(Shop {
        statuses: None,
        ..Shop::default()
    })
    .await;
    assert_eq!(
        world.go("no-status", &["closed"]).await,
        Ok(at("closed", "Closed"))
    );
    let moved = world.go("open", &["closed"]).await;
    assert!(matches!(moved, Err(PortError::Changed { .. })), "{moved:?}");
}

#[tokio::test(start_paused = true)]
async fn what_github_can_not_do_is_refused_with_a_way_out() {
    let in_todo = || Shop {
        status: Some("S2"),
        ..Shop::default()
    };
    let world = World::new(in_todo()).await;
    let why = world.never("S2", &BACKLOG[1..]).await;
    assert!(why.contains("can't take the status away"), "{why}");
    let world = World::new(Shop {
        status: Some("S5"),
        is_open: false,
        ..Shop::default()
    })
    .await;
    let why = world.never("S5", &["no-status"]).await;
    assert!(why.contains("To open it again"), "{why}");

    let duplicate = planning("S7", "Duplicate", "duplicate", "CLOSED");
    let mut statuses = all_statuses();
    statuses.push(duplicate);
    let shop = Shop {
        statuses: Some(statuses),
        ..in_todo()
    };
    let world = World::new(shop).await;
    for to in ["S7", "duplicate"] {
        let why = world.never("S2", &[to]).await;
        assert!(why.contains("which issue it repeats"), "{to}: {why}");
    }

    // Another repo has the status of that column.
    let why = world.never("S2", &["T9"]).await;
    assert!(why.contains("shop/pay has no status"), "{why}");
    assert_eq!(world.changes(), [""; 0]);

    let world = World::on_project(Some(("O1", "Todo")), Shop::default()).await;
    let why = world.never("project:O1", &["project:O9"]).await;
    assert!(why.contains("Sync"), "{why}");
    assert_eq!(world.changes(), [""; 0]);
}

/// Its ID goes on to work, and its new repo may not be on the board at all.
#[tokio::test(start_paused = true)]
async fn an_issue_that_went_to_another_repo_is_left_alone() {
    let world = World::new(Shop {
        repo: "shop/web",
        ..Shop::default()
    })
    .await;
    let why = world.refusal("no-status", &["S3"]).await;
    assert!(why.contains("is shop/web#12 now"), "{why}");
    assert_eq!(world.changes(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_left_the_project_is_left_alone() {
    let world = World::on_project(Some(("O1", "Todo")), Shop::default()).await;
    world.shop.lock().expect("lock").projects = vec![Some("PVT_1")];
    let why = world.refusal("project:O1", &["project:O2"]).await;
    assert!(why.contains("isn't in the Project any more"), "{why}");

    // Perhaps it is, and GitHub didn't say so.
    for (projects, more_projects) in [(vec![None], 0), (vec![Some("PVT_1")], 1)] {
        {
            let mut shop = world.shop.lock().expect("lock");
            (shop.projects, shop.more_projects) = (projects, more_projects);
        }
        let why = world.refusal("project:O1", &["project:O2"]).await;
        assert!(why.contains("didn't say"), "{why}");
    }
    assert_eq!(world.changes(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn nothing_moves_if_github_did_not_say_where_the_issue_is() {
    for path in ["node.status", "node.repository.planningStatuses"] {
        let world = World::new(Shop {
            errors: vec![("FORBIDDEN", path)],
            ..Shop::default()
        })
        .await;
        let moved = world.go("no-status", &["S3"]).await;
        assert!(
            matches!(moved, Err(PortError::NotSent(_) | PortError::Refused(_))),
            "{path}: {moved:?}"
        );
        assert_eq!(world.changes(), [""; 0], "{path}");
    }
    let shop = Shop {
        errors: vec![("FORBIDDEN", "node.projectItems.nodes.2.choice")],
        ..Shop::default()
    };
    let world = World::on_project(None, shop).await;
    world.refusal("project:no-status", &["project:O2"]).await;
    assert_eq!(world.changes(), [""; 0]);
}

/// One of a Project that the login may not see is none of our business.
#[tokio::test(start_paused = true)]
async fn another_project_that_is_closed_to_the_login_does_not_matter() {
    let shop = Shop {
        errors: vec![("FORBIDDEN", "node.projectItems.nodes.1")],
        ..Shop::default()
    };
    let world = World::on_project(Some(("O1", "Todo")), shop).await;
    assert_eq!(
        world.go("project:O1", &["project:O3"]).await,
        Ok(at("project:O3", "Done"))
    );
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_can_not_be_read_does_not_move() {
    for reply in [
        Reply::graph(&json!({"node": null}), &[]),
        Reply::text(502, ""),
    ] {
        let world = World::new(Shop {
            broken_issue: Some(reply),
            ..Shop::default()
        })
        .await;
        let moved = world.go("no-status", &["S3"]).await;
        let is_certain = matches!(moved, Err(PortError::NotSent(_) | PortError::Refused(_)));
        assert!(is_certain, "{moved:?}");
        assert_eq!(world.changes(), [""; 0]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_lost_answer_leaves_open_whether_the_issue_moved() {
    for lost in [
        Reply::text(502, ""),
        Reply::json(200, &json!({"data": {"made": {"issue": {}}}})),
        Reply::json(200, &json!({"data": {"made": {"projectV2Item": null}}})),
        // It has a status now, only not one that GitHub says.
        Reply::json(
            200,
            &json!({"data": {"made": {"issue": {"state": "OPEN"}}}}),
        ),
    ] {
        let shop = || Shop {
            lost: Some(lost.clone()),
            ..Shop::default()
        };
        let own = World::new(shop()).await;
        let moved = own.go("no-status", &["S3"]).await;
        assert!(matches!(moved, Err(PortError::NoAnswer(_))), "{moved:?}");
        let project = World::on_project(None, shop()).await;
        let moved = project.go("project:no-status", &["project:O2"]).await;
        assert!(matches!(moved, Err(PortError::NoAnswer(_))), "{moved:?}");
        // The next look says what became of it.
        assert_eq!(own.go("S3", &["S3"]).await, Ok(at("S3", "In progress")));
    }
}

/// Reading a Project needs less, so that a board can be there which nobody may change.
#[tokio::test(start_paused = true)]
async fn a_login_that_only_reads_projects_hears_how_to_get_the_right() {
    let message = "Your token has not been granted the required scopes to execute this query. \
                   The 'updateProjectV2ItemFieldValue' field requires one of the following \
                   scopes: ['project'], but your token has only been granted the: ['read:project', \
                   'repo'] scopes.";
    let error = json!({"type": "INSUFFICIENT_SCOPES", "message": message});
    let shop = Shop {
        refusal: Some(Reply::json(200, &json!({"errors": [error]}))),
        ..Shop::default()
    };
    let world = World::on_project(Some(("O1", "Todo")), shop).await;
    let why = world.refusal("project:O1", &["project:O2"]).await;
    assert!(why.contains("read Projects, but not change them"), "{why}");
    assert!(why.contains("gh auth refresh -s project"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn a_user_without_the_right_hears_what_github_says() {
    let message = "alex does not have the correct permissions to execute `SetIssueStatus`";
    let error = json!({"type": "FORBIDDEN", "path": ["made"], "message": message});
    let shop = Shop {
        refusal: Some(Reply::json(
            200,
            &json!({"data": {"made": null}, "errors": [error]}),
        )),
        ..Shop::default()
    };
    let world = World::new(shop).await;
    let why = world.refusal("no-status", &["S3"]).await;
    assert!(
        why.contains("does not have the correct permissions"),
        "{why}"
    );
}

/// The engine waits for 20 seconds, and then nobody would know what became of it.
#[tokio::test(start_paused = true)]
async fn a_slow_look_ends_in_time_and_nothing_is_sent() {
    let world = World::new(Shop {
        takes: Duration::from_secs(60),
        ..Shop::default()
    })
    .await;
    let start = Instant::now();
    world.refusal("no-status", &["S3"]).await;
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(world.changes(), [""; 0]);
}

/// GitHub wants a second between two changes, so the last ones wait for long. Somebody else
/// can have moved the issue by then.
#[tokio::test(start_paused = true)]
async fn a_move_that_waited_for_long_is_not_sent() {
    let world = World::new(Shop::default()).await;
    let go = || world.go("no-status", &["S3"]);
    let results = tokio::join!(go(), go(), go(), go(), go(), go());
    let results = <[_; 6]>::from(results);
    let (sent, late): (Vec<_>, Vec<_>) = results.into_iter().partition(Result::is_ok);
    assert!(sent.len() < 6, "the last one would wait for five seconds");
    assert_eq!(world.changes().len(), sent.len());
    for result in late {
        assert!(matches!(result, Err(PortError::NotSent(_))), "{result:?}");
    }
}

/// Whether GitHub has the issue closed after it moved from one of these to the other.
async fn closed_after(world: &World, from: &str, to: &str) -> IssueClosed {
    let change = StatusMove {
        id: IssueId("I_12".into()),
        key: StoryKey("shop/pay#12".into()),
        expected: StatusId(from.into()),
        to: vec![StatusId(to.into())],
        via: None,
        fields: Vec::new(),
    };
    let moved = world.issues.move_story(&change).await;
    moved.expect("moved").closed
}

/// A closed issue whose card stands in the last column of the Project.
async fn done_on_project(shop: Shop) -> World {
    let shop = Shop {
        is_open: false,
        reason: Some("COMPLETED"),
        ..shop
    };
    World::on_project(Some(("O3", "Done")), shop).await
}

#[tokio::test(start_paused = true)]
async fn a_move_on_a_project_leaves_a_closed_issue_closed() {
    let world = done_on_project(Shop::default()).await;

    let moved = closed_after(&world, "project:O3", "project:O2").await;
    let stayed = closed_after(&world, "project:O2", "project:O2").await;

    assert_eq!([moved, stayed], [IssueClosed::Yes; 2]);
}

/// GitHub: "choosing an open status reopens a closed one", with its answer or a moment later.
#[tokio::test(start_paused = true)]
async fn a_project_that_shares_its_statuses_opens_the_issue_again() {
    for milliseconds in [0, 900] {
        let world = done_on_project(Shop {
            opens_after: Some(Duration::from_millis(milliseconds)),
            ..Shop::default()
        })
        .await;

        let closed = closed_after(&world, "project:O3", "project:O2").await;

        assert_eq!(closed, IssueClosed::No, "{milliseconds}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_look_after_a_move_is_no_failed_move() {
    let broken = [
        Reply::text(500, ""),
        Reply::graph(&json!({"node": null}), &[]),
        Reply::json(200, &json!({})).after(Duration::from_secs(60)),
    ];
    for broken_look in broken {
        let world = done_on_project(Shop {
            broken_look: Some(broken_look),
            ..Shop::default()
        })
        .await;
        let start = Instant::now();

        let closed = closed_after(&world, "project:O3", "project:O2").await;

        assert_eq!(closed, IssueClosed::Perhaps);
        assert_eq!(world.changes(), ["Choose"]);
        assert!(start.elapsed() < CHANGE_LIMIT, "the engine still waits");
    }
}

#[tokio::test(start_paused = true)]
async fn a_project_that_says_nothing_about_its_issue_is_asked() {
    let silent = || Shop {
        is_silent: true,
        ..Shop::default()
    };
    let world = done_on_project(silent()).await;
    let closed = closed_after(&world, "project:O3", "project:O2").await;
    assert_eq!(closed, IssueClosed::Yes);

    let world = World::on_project(Some(("O1", "Todo")), silent()).await;
    let closed = closed_after(&world, "project:O1", "project:O2").await;
    assert_eq!(closed, IssueClosed::No);
}

/// The move is made, and with a look the engine would stop waiting for it.
#[tokio::test(start_paused = true)]
async fn after_a_slow_move_there_is_no_time_to_look() {
    let item = json!({"id": "PVTI_PVT_7", "content": {"state": "CLOSED"}});
    let made = Reply::json(200, &json!({"data": {"made": {"projectV2Item": item}}}));
    let world = done_on_project(Shop {
        takes: Duration::from_secs(7),
        lost: Some(made.after(Duration::from_millis(12_300))),
        ..Shop::default()
    })
    .await;
    let start = Instant::now();

    let closed = closed_after(&world, "project:O3", "project:O2").await;

    assert_eq!(closed, IssueClosed::Perhaps);
    assert!(start.elapsed() < CHANGE_LIMIT, "{:?}", start.elapsed());
}

/// Only one that is still closed can be opened a moment later.
#[tokio::test(start_paused = true)]
async fn a_move_after_which_the_issue_is_open_needs_no_look() {
    let open = World::on_project(Some(("O1", "Todo")), Shop::default()).await;
    let opened = done_on_project(Shop {
        opens_after: Some(Duration::ZERO),
        ..Shop::default()
    })
    .await;
    for (world, from) in [(open, "project:O1"), (opened, "project:O3")] {
        let closed = closed_after(&world, from, "project:O2").await;

        assert_eq!(closed, IssueClosed::No);
        let asked = questions(&world.fake);
        let mut asked = asked.iter().filter_map(Seen::operation);
        assert!(asked.all(|name| *name != *"StateAfter"), "{from}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_move_says_whether_it_closed_or_opened_the_issue() {
    let world = World::new(Shop {
        statuses: None,
        ..Shop::default()
    })
    .await;

    let closed = closed_after(&world, "open", "closed").await;
    let opened = closed_after(&world, "closed", "open").await;

    assert_eq!([closed, opened], [IssueClosed::Yes, IssueClosed::No]);
}
