//! A Jira server for tests.

use std::sync::Arc;

use serde_json::json;

use super::JiraCloud;
use super::client::Client;
use super::web;
use crate::domain::Person;
use crate::http::fake::Service;
use crate::http::web::Web;
use crate::secrets::Secret;

pub use crate::http::fake::{Reply, Seen};

pub mod activity;
pub mod create;
pub mod data;
mod edit;
pub mod posts;
pub mod reader;
mod sprints;
mod whole;
pub mod writes;

use data::Data;

pub const SITE: &str = "example.atlassian.net";
pub const API: &str = "api.atlassian.com";

pub type Fake = crate::http::fake::Fake<Data>;

/// A client of a Jira with this data, whose clock is that of the data.
pub fn cloud(data: Data) -> (Fake, JiraCloud) {
    let fake = Fake::start();
    fake.hold(data);
    let jira = cloud_on(&fake);
    (fake, jira)
}

/// Another client of the same Jira, such as after a start of the engine.
pub fn cloud_on(fake: &Fake) -> JiraCloud {
    let time = fake.edit(|data| data.clock.clone());
    let web = Web::to_fake(fake);
    let base = web::site(&web, SITE).expect("a site");
    let client = Client::new(web, base, "alex@example.com", &Secret::new("made-up-token"));
    let me = Person {
        id: "alex-1".into(),
        name: "Alex".into(),
    };
    let jira = JiraCloud::new(client, SITE, me, 7, Arc::default());
    jira.with_clock(Box::new(move || time.running()))
}

impl Service for Data {
    fn answer(&mut self, seen: &Seen) -> Option<Reply> {
        // Its own method, not this one.
        Self::answer(self, seen)
    }

    fn unlike(&mut self) -> Vec<String> {
        std::mem::take(&mut self.unlike)
    }

    fn missing(route: &str) -> Reply {
        Reply::error(404, &format!("The fake has no answer to {route}."))
    }
}

/// What only Jira answers.
pub trait JiraReply {
    /// Jira's usual way to say what is wrong.
    fn error(status: u16, message: &str) -> Self;
}

impl JiraReply for Reply {
    fn error(status: u16, message: &str) -> Self {
        Self::json(status, &json!({"errorMessages": [message], "errors": {}}))
    }
}
