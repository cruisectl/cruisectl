//! The engine with the client of GitHub, against a made-up GitHub.

mod away;
mod runs;

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::hub::Hub;
use crate::domain::{Gap, ItemRef, Pr, PrState, Repo, Run};
use crate::github::fake::{GitHubReply, Reply};
use crate::github::made_up::node;
use crate::github::made_up_runs::{failed, passed, waiting, with};
use crate::github::world::*;
use crate::ports::GitHub as _;

/// One round of the engine.
async fn round(world: &World, hub: &mut Hub) {
    let ask = hub.next_ask(Timestamp::now());
    let fetched = world.fetch(&ask).await;
    hub.take(&ask, fetched, Timestamp::now()).expect("data");
}
