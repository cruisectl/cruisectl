//! The client against the fake server. Where no program runs, time is paused, so
//! waiting costs none.

mod activity;
mod changes;
mod ends;
mod failure;
mod failure_trouble;
mod file;
mod gh;
mod graphql;
mod lacks;
mod limits;
mod login;
mod logs;
mod reading;
mod renewal;
mod secrets;
mod since;
mod trouble;
mod waiting;
mod writing;

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use super::answer::{Denied, GitHubAnswer, Missing};
use super::client::Client;
use super::error::Failed;
use super::fake::{API, Data, Fake, GitHubReply, Reply, Seen};
use super::gh::Gh;
use super::line::Webs;
use super::login::{Token, connect_over};
pub(super) use super::made_up::{MINE, alex, no_gh, pass, start, up, web};
use crate::http::web::Web;
use crate::secrets::{Hidden, Secret};

const ALEX: &str = "101";
const REPO: [&str; 3] = ["repos", "shop", "pay"];
const PAY: &str = "/repos/shop/pay";

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Named {
    name: String,
}

/// A client, and a repo that has these answers for it.
async fn repo(replies: Vec<Reply>) -> (Fake, Client) {
    let (fake, client) = start(alex()).await;
    for reply in replies {
        fake.on("GET", API, PAY, reply);
    }
    (fake, client)
}

async fn read(client: &Client) -> Result<Named, Failed> {
    let repo = client.get::<Named>(&REPO, &[]).await?;
    Ok(whole(repo.into_inner().as_ref().clone()))
}

fn whole<T>(found: GitHubAnswer<T>) -> T {
    let (value, missing) = found.split();
    assert_eq!(missing, None);
    value
}

fn pay() -> Reply {
    Reply::json(200, &json!({"name": "pay"}))
}

/// Everything but the question who is logged in.
fn asked(fake: &Fake) -> Vec<Seen> {
    let is_other = |seen: &Seen| seen.url.path() != "/user";
    fake.seen().into_iter().filter(is_other).collect()
}
