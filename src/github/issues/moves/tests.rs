//! Moves against a GitHub with one issue. Time is paused.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use crate::domain::{IssueId, Status, StatusId, StoryKey};
use crate::github::fake::{Data, Fake, Reply, Seen};
use crate::github::issues::Issues;
use crate::github::issues::tests::{all_statuses, planning, questions, with};
use crate::github::tests::start;
use crate::ports::{Jira, PortError, StatusMove};

/// What GitHub has. Its answers and changes follow from that.
struct Shop {
    repo: &'static str,
    is_open: bool,
    reason: Option<&'static str>,
    status: Option<&'static str>,
    /// Those of the repo. `None` without the preview.
    statuses: Option<Vec<Value>>,
    /// Whether GitHub doesn't even know the fields of the preview.
    is_old: bool,
    choice: Option<(&'static str, &'static str)>,
    /// The field of the Project, if it has one.
    field: Option<&'static str>,
    /// The Projects that have the issue. `null` for one that the login may not see.
    projects: Vec<Option<&'static str>>,
    more_projects: usize,
    /// Errors as pairs of type and path, beside the answer to where the issue is.
    errors: Vec<(&'static str, &'static str)>,
    broken_project: Option<Reply>,
    broken_issue: Option<Reply>,
    /// The answer to every change, which isn't made then.
    refusal: Option<Reply>,
    /// What each change answers after it was made.
    lost: Option<Reply>,
    /// How long each question takes.
    takes: Duration,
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
        let project = json!({"id": "PVT_7", "fields": {"nodes": fields}});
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
        if asked["hasField"] == true {
            assert_eq!(asked["field"].as_str(), self.field);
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
            json!({"projectV2Item": {"id": "PVTI_PVT_7"}})
        })
    }
}

fn leak(value: &Value) -> &'static str {
    value.as_str().expect("a text").to_string().leak()
}

type Change = fn(&mut Shop, &Value) -> Reply;

struct World {
    fake: Fake,
    shop: Arc<Mutex<Shop>>,
    issues: Issues,
}

impl World {
    async fn new(shop: Shop) -> Self {
        Self::with(shop, None).await
    }

    /// The Project `shop/7` with the issue, which has this choice there.
    async fn on_project(choice: Option<(&'static str, &'static str)>, shop: Shop) -> Self {
        let shop = Shop {
            choice,
            field: Some("Status "),
            projects: vec![Some("PVT_1"), None, Some("PVT_7")],
            ..shop
        };
        Self::with(shop, Some("shop/7")).await
    }

    async fn with(shop: Shop, project: Option<&str>) -> Self {
        let shop = Arc::new(Mutex::new(shop));
        let all = (shop.clone(), shop.clone());
        let mut data = Data::default()
            .person("ghp_made-up-by-alex", 101, "alex")
            .answers("ProjectFields", move |_| {
                all.0.lock().expect("lock").fields()
            })
            .answers_text("WhereIs", move |asked, question| {
                let shop = all.1.lock().expect("lock");
                shop.place(asked, question).after(shop.takes)
            });
        let changes: [(&str, Change); 5] = [
            ("SetStatus", Shop::set_status),
            ("Close", Shop::close),
            ("Reopen", Shop::reopen),
            ("Choose", Shop::choose),
            ("Clear", Shop::choose),
        ];
        for (name, change) in changes {
            let shop = shop.clone();
            data = data.answers(name, move |asked| {
                change(&mut shop.lock().expect("lock"), asked)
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
        let Status { id, name } = now;
        Ok((id.0, name))
    }

    async fn refusal(&self, from: &str, to: &[&str]) -> String {
        match self.go(from, to).await {
            Err(PortError::Refused(why) | PortError::NotSent(why)) => why,
            other => panic!("not refused: {other:?}"),
        }
    }

    /// The names of the changes so far.
    fn changes(&self) -> Vec<String> {
        let all = questions(&self.fake);
        let mut names: Vec<_> = all.iter().filter_map(Seen::operation).collect();
        names.retain(|name| !["ProjectFields", "WhereIs"].contains(&&**name));
        names
    }
}

fn at(id: &str, name: &str) -> (String, String) {
    (id.into(), name.into())
}

const BACKLOG: [&str; 4] = ["S1", "no-status", "open", "unread"];
const DONE: [&str; 5] = ["S5", "S6", "closed", "not-planned", "duplicate"];
/// The columns of the Project.
const NO_CHOICE: [&str; 3] = ["no-status", "open", "unread"];
const LAST: [&str; 4] = ["O3", "closed", "not-planned", "duplicate"];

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
    assert_eq!(world.go("O1", &["O2"]).await, Ok(at("O2", "In progress")));
    assert_eq!(world.go("O2", &LAST).await, Ok(at("O3", "Done")));
    assert_eq!(
        world.go("O3", &NO_CHOICE).await,
        Ok(at("no-status", "No status"))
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
        world.go("closed", &["O2"]).await,
        Ok(at("O2", "In progress"))
    );
    assert_eq!(
        world.go("O2", &["closed"]).await,
        Ok(at("closed", "Closed"))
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
    let why = world.refusal("O2", &NO_CHOICE).await;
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

/// The board shows the issues of the repos then.
#[tokio::test(start_paused = true)]
async fn a_project_that_is_closed_to_the_login_does_not_stop_a_move() {
    let gone = Reply::graph(&json!({"repositoryOwner": null}), &[]);
    let shop = Shop {
        status: Some("S2"),
        broken_project: Some(gone),
        ..Shop::default()
    };
    let world = World::with(shop, Some("shop/7")).await;
    assert_eq!(world.go("S2", &["S3"]).await, Ok(at("S3", "In progress")));
}

/// Otherwise the issue could get a status that its board doesn't show.
#[tokio::test(start_paused = true)]
async fn a_project_that_can_not_be_read_right_now_does() {
    let shop = Shop {
        status: Some("S2"),
        broken_project: Some(Reply::text(502, "")),
        ..Shop::default()
    };
    let world = World::with(shop, Some("shop/7")).await;
    let moved = world.go("S2", &["S3"]).await;
    assert!(matches!(moved, Err(PortError::NotSent(_))), "{moved:?}");
    assert_eq!(world.changes(), [""; 0]);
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
    assert_eq!(project.go("O1", &["O3"]).await, theirs("In progress"));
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
    let stays = world.go("no-status", &NO_CHOICE).await;
    assert_eq!(stays, Ok(at("no-status", "No status")));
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
    let why = world.refusal("S2", &NO_CHOICE).await;
    assert!(why.contains("can't take the status away"), "{why}");

    let duplicate = planning("S7", "Duplicate", "duplicate", "CLOSED");
    let mut statuses = all_statuses();
    statuses.push(duplicate);
    let shop = Shop {
        statuses: Some(statuses),
        ..in_todo()
    };
    let world = World::new(shop).await;
    for to in ["S7", "duplicate"] {
        let why = world.refusal("S2", &[to]).await;
        assert!(why.contains("which issue it repeats"), "{to}: {why}");
    }

    // Another repo has the status of that column.
    let why = world.refusal("S2", &["T9"]).await;
    assert!(why.contains("shop/pay has no status"), "{why}");
    assert_eq!(world.changes(), [""; 0]);

    let world = World::on_project(Some(("O1", "Todo")), Shop::default()).await;
    let why = world.refusal("O1", &["O9"]).await;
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
    let why = world.refusal("O1", &["O2"]).await;
    assert!(why.contains("isn't in the Project any more"), "{why}");

    // Perhaps it is, and GitHub didn't say so.
    for (projects, more_projects) in [(vec![None], 0), (vec![Some("PVT_1")], 1)] {
        {
            let mut shop = world.shop.lock().expect("lock");
            (shop.projects, shop.more_projects) = (projects, more_projects);
        }
        let why = world.refusal("O1", &["O2"]).await;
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
    world.refusal("no-status", &["O2"]).await;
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
    assert_eq!(world.go("O1", &["O3"]).await, Ok(at("O3", "Done")));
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
        let moved = project.go("no-status", &["O2"]).await;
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
    let why = world.refusal("O1", &["O2"]).await;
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
