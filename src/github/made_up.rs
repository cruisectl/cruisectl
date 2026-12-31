//! What tests need beside the made-up GitHub.

use std::cell::Cell;
use std::time::Duration;

use serde_json::{Value, json};

use super::client::Client;
use super::fake::{Data, Fake};
use super::gh::Gh;
use super::line::Webs;
use super::login::{Token, connect_over};
use crate::http::web::Web;
use crate::secrets::{Hidden, Secret};

/// A `gh` that isn't installed. The real one must never run here.
pub fn no_gh() -> Gh {
    Gh::of(vec!["/nowhere/gh".into()])
}

pub fn web(fake: &Fake) -> Webs {
    let web = Web::unpacking_to_fake(fake);
    Webs {
        api: web.clone(),
        outside: web,
        clock: up,
        hidden: Hidden::default(),
    }
}

thread_local! {
    /// How long the computer is on. Every test has a thread of its own.
    pub static UP: Cell<Duration> = const { Cell::new(Duration::from_secs(5_000)) };
}

pub fn up() -> Duration {
    UP.get()
}

/// Asleep or not.
pub fn pass(seconds: u64) {
    UP.set(UP.get() + Duration::from_secs(seconds));
}

/// A pull request as GitHub gives it, with nothing special about it.
pub fn node(number: u32) -> Value {
    json!({
        "number": number,
        "url": format!("https://github.com/shop/pay/pull/{number}"),
        "title": "Retry failed webhooks",
        "body": "",
        "isDraft": false,
        "state": "OPEN",
        "updatedAt": "2026-12-23T10:00:00Z",
        "mergedAt": null,
        "closedAt": null,
        "headRefName": format!("feat/{number}"),
        "headRefOid": "a1",
        "baseRefName": "main",
        "isCrossRepository": false,
        "headRepositoryOwner": {"login": "shop"},
        "author": {"__typename": "User", "login": "lena", "databaseId": 102},
        "mergeable": "MERGEABLE",
        "mergeStateStatus": "CLEAN",
        "reviewDecision": null,
        "isInMergeQueue": false,
        "isMergeQueueEnabled": false,
        "reviewRequests": {"totalCount": 0, "nodes": []},
        "latestOpinionatedReviews": {"totalCount": 0, "nodes": []},
        "reviewThreads": {"totalCount": 0, "nodes": []},
        "commits": {"nodes": [{"commit": {"oid": "a1", "statusCheckRollup": null}}]},
    })
}

pub const MINE: &str = "ghp_made-up-by-alex";

pub fn alex() -> Data {
    Data::default().person(MINE, 101, "alex")
}

/// A client with a token of its own.
pub async fn client(fake: &Fake) -> Client {
    let token = Token::Own(Secret::new(MINE));
    let connected = connect_over(web(fake), &no_gh(), "github.com", token).await;
    connected.expect("should connect").client
}

pub async fn start(data: Data) -> (Fake, Client) {
    let fake = Fake::start();
    fake.hold(data);
    let client = client(&fake).await;
    (fake, client)
}
