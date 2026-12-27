//! Issues of GitHub as stories, for boards without Jira.
//!
//! So far they can only be read. Without a Project, GitHub has no sprints and no order
//! that somebody chose, so the newest issue comes first.

mod list;
mod one;
mod status;

use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use tokio::sync::Mutex;

use self::list::Lists;
use self::status::Preview;
use super::client::Client;
use super::error::Failed;
use super::found::Missing;
use super::reader::Reader;
use crate::domain::{Status, StoryDetails, StoryKey};
use crate::ports::{
    Ask, Fetched, Jira, PortError, RankMove, Refusal, SprintMove, StatusMove, Unplanned,
};

/// The issues of some repos, with one login.
#[derive(Debug)]
pub struct Issues {
    client: Client,
    /// With their owners, such as `shop/pay`.
    repos: Vec<String>,
    lists: Mutex<Lists>,
    preview: Preview,
    /// The user wants to see what is there now.
    is_urgent: AtomicBool,
}

impl Issues {
    pub fn new(client: Client, repos: Vec<String>) -> Self {
        Self {
            client,
            repos,
            lists: Mutex::default(),
            preview: Preview::default(),
            is_urgent: AtomicBool::default(),
        }
    }

    fn reader(&self) -> Reader {
        Reader::new(self.client.clone())
    }
}

#[async_trait]
impl Jira for Issues {
    async fn fetch(&self, ask: &Ask) -> Result<Fetched, PortError> {
        let mut lists = self.lists.lock().await;
        let is_urgent = self.is_urgent.swap(false, Ordering::Relaxed);
        let all = list::All {
            on: &self.reader(),
            preview: &self.preview,
            repos: &self.repos,
        };
        Ok(all.fetch(ask, is_urgent, &mut lists).await?)
    }

    async fn details(
        &self,
        key: &StoryKey,
        known_comments: Option<u64>,
    ) -> Result<StoryDetails, PortError> {
        let reader = self.reader().for_user();
        Ok(one::read(&reader, &self.preview, key, known_comments).await?)
    }

    async fn move_story(&self, _: &StatusMove) -> Result<Status, PortError> {
        Err(only_read())
    }

    async fn rank(&self, _: &RankMove) -> Result<(), PortError> {
        Err(only_read())
    }

    async fn set_sprint(&self, _: &SprintMove) -> Result<Vec<Refusal>, Unplanned> {
        Err(only_read().into())
    }

    fn try_login_again(&self) {
        self.client.try_login_again();
        self.preview.look_again();
        self.is_urgent.store(true, Ordering::Relaxed);
    }
}

/// Why this part of an answer can be wrong, if anything that GitHub says can be about it.
/// An error without a place, or with one above this, can be about all that is in there.
fn reason(missing: Option<&Missing>, path: &str) -> Option<String> {
    let is_in = |one: &str, other: &str| {
        let rest = one.strip_prefix(other);
        rest.is_some_and(|rest| other.is_empty() || rest.is_empty() || rest.starts_with('.'))
    };
    match missing? {
        Missing::Items => Some(Failed::Sso { link: None }.to_string()),
        Missing::Denied(all) => {
            let mut all = all.iter();
            let found = all.find(|it| is_in(path, &it.path) || is_in(&it.path, path));
            found.map(|denied| denied.why.to_string())
        }
    }
}

fn only_read() -> PortError {
    let text = "cruisectl can't change issues of GitHub yet. Change this one on GitHub.";
    PortError::NotSent(text.into())
}

#[cfg(test)]
mod tests;
