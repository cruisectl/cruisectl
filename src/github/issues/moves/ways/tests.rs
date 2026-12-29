use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use crate::domain::{Status, StatusId, StoryKey};
use crate::github::fake::Reply;
use crate::github::issues::moves::tests::{Shop, World};
use crate::github::issues::one::NO_KEY;
use crate::github::issues::tests::questions;
use crate::ports::{Jira, PortError, StoryWays};

impl World {
    async fn ways(&self) -> Result<StoryWays, PortError> {
        self.ways_of("shop/pay#12").await
    }

    async fn ways_of(&self, key: &str) -> Result<StoryWays, PortError> {
        self.issues.story_ways(&StoryKey(key.into())).await
    }

    async fn no_ways(&self) -> String {
        let ways = self.ways().await;
        ways.expect_err("nobody can know them").to_string()
    }
}

fn status(id: &str, name: &str) -> Status {
    Status {
        id: StatusId(id.into()),
        name: name.into(),
    }
}

/// As GitHub leaves it open, all of them are both what the issue can have and where it can go.
fn from(now: Status, all: &[(&str, &str)]) -> StoryWays {
    let all: Vec<_> = all.iter().map(|(id, name)| status(id, name)).collect();
    StoryWays {
        now,
        statuses: Some(all.clone()),
        ways: Some(all),
    }
}

const OF_REPO: [(&str, &str); 6] = [
    ("S1", "Backlog"),
    ("S2", "Todo"),
    ("S3", "In progress"),
    ("S4", "In review"),
    ("S6", "Not planned"),
    ("S5", "Done"),
];
const OF_PROJECT: [(&str, &str); 3] = [
    ("project:O1", "Todo"),
    ("project:O2", "In progress"),
    ("project:O3", "Done"),
];

#[tokio::test(start_paused = true)]
async fn an_issue_can_go_to_each_status_of_its_repo() {
    let shop = |status| Shop {
        status,
        ..Shop::default()
    };
    let world = World::new(shop(Some("S3"))).await;
    let expected = from(status("S3", "In progress"), &OF_REPO);
    assert_eq!(world.ways().await, Ok(expected));

    let world = World::new(shop(None)).await;
    let expected = from(status("no-status", "No status"), &OF_REPO);
    assert_eq!(world.ways().await, Ok(expected));
    assert_eq!(world.changes(), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn without_statuses_an_issue_is_open_or_closed() {
    let all = [("open", "Open"), ("closed", "Closed")];
    for is_old in [true, false] {
        let world = World::new(Shop {
            statuses: None,
            is_old,
            ..Shop::default()
        })
        .await;
        let expected = from(status("open", "Open"), &all);
        assert_eq!(world.ways().await, Ok(expected));
    }

    // The preview is there, but this repo has none.
    let world = World::new(Shop {
        statuses: Some(Vec::new()),
        ..Shop::default()
    })
    .await;
    let all = [("no-status", "No status"), ("closed", "Closed")];
    let expected = from(status("no-status", "No status"), &all);
    assert_eq!(world.ways().await, Ok(expected));
}

#[tokio::test(start_paused = true)]
async fn on_a_project_the_ways_are_its_choices() {
    let world = World::on_project(Some(("O2", "In progress")), Shop::default()).await;
    let expected = from(status("project:O2", "In progress"), &OF_PROJECT);
    assert_eq!(world.ways().await, Ok(expected));

    let world = World::on_project(None, Shop::default()).await;
    let expected = from(status("project:no-status", "No status"), &OF_PROJECT);
    assert_eq!(world.ways().await, Ok(expected));
}

/// Its board shows the statuses of the issues then.
#[tokio::test(start_paused = true)]
async fn a_project_without_a_status_leaves_the_ways_to_the_issue() {
    let world = World::with(Shop::default(), Some("shop/7")).await;
    let expected = from(status("no-status", "No status"), &OF_REPO);
    assert_eq!(world.ways().await, Ok(expected));
}

/// One status that nobody could read may be the one that somebody looks for.
#[tokio::test(start_paused = true)]
async fn a_status_that_is_missing_leaves_the_others_open() {
    let mut statuses = crate::github::issues::tests::all_statuses();
    statuses.push(Value::Null);
    let world = World::new(Shop {
        statuses: Some(statuses),
        ..Shop::default()
    })
    .await;
    let expected = StoryWays {
        now: status("no-status", "No status"),
        statuses: None,
        ways: None,
    };
    assert_eq!(world.ways().await, Ok(expected));
}

#[tokio::test(start_paused = true)]
async fn a_project_that_can_not_be_read_gives_no_ways() {
    let not_found = json!([{"type": "NOT_FOUND", "path": ["repositoryOwner", "projectV2"],
        "message": "Could not resolve to a ProjectV2 with the number 7."}]);
    let body = json!({"data": {"repositoryOwner": {"projectV2": null}}, "errors": not_found});
    for (reply, expected) in [
        (Reply::json(200, &body), "shop/7 can't be read"),
        (Reply::text(502, ""), "502"),
    ] {
        let shop = Shop {
            broken_project: Some(reply),
            ..Shop::default()
        };
        let world = World::on_project(None, shop).await;
        let why = world.no_ways().await;
        assert!(why.contains(expected), "{why}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_is_somewhere_else_has_no_ways() {
    let world = World::new(Shop {
        repo: "shop/web",
        ..Shop::default()
    })
    .await;
    let why = world.no_ways().await;
    assert!(why.contains("is shop/web#12 now"), "{why}");

    let world = World::on_project(None, Shop::default()).await;
    world.shop.lock().expect("lock").projects = vec![Some("PVT_1")];
    let why = world.no_ways().await;
    assert!(why.contains("isn't in the Project any more"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn what_github_did_not_give_is_not_guessed() {
    for path in ["node.status", "node.repository.planningStatuses"] {
        let world = World::new(Shop {
            errors: vec![("FORBIDDEN", path)],
            ..Shop::default()
        })
        .await;
        assert!(world.ways().await.is_err(), "{path}");
    }
    let world = World::new(Shop {
        broken_issue: Some(Reply::graph(&json!({"node": null}), &[])),
        ..Shop::default()
    })
    .await;
    assert!(world.ways().await.is_err());
}

#[tokio::test(start_paused = true)]
async fn an_issue_that_is_not_there_has_no_ways() {
    let world = World::new(Shop::default()).await;
    let error = world.ways_of("shop/pay#13").await;
    assert_eq!(error, Err(crate::github::error::Failed::NotFound.into()));

    let asked = questions(&world.fake).len();
    let error = world.ways_of("PAY-12").await;
    assert_eq!(error, Err(PortError::Refused(NO_KEY.into())));
    assert_eq!(questions(&world.fake).len(), asked);
}

/// A form waits for it, and the engine gives up after 20 seconds.
#[tokio::test(start_paused = true)]
async fn a_slow_answer_about_the_ways_ends_in_time() {
    let world = World::new(Shop {
        takes: Duration::from_secs(60),
        ..Shop::default()
    })
    .await;
    let start = Instant::now();
    world.no_ways().await;
    assert!(start.elapsed() < Duration::from_secs(20));
}
