//! Issues of GitHub as stories, for boards without Jira.
//!
//! They can be read, commented on and moved to another column. A Project can give them
//! columns, sprints, estimates and an order. Without one, GitHub has no sprints and no order
//! that somebody chose, so the newest issue comes first.

mod list;
mod look;
mod moves;
mod one;
mod project;
mod status;
mod talk;

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use jiff::Timestamp;
use tokio::sync::Mutex;

use self::list::Lists;
use self::look::{Given, Look, about};
use self::project::{Plan, Project, order};
use self::status::Preview;
use super::answer::Missing;
use super::client::Client;
use super::error::Failed;
use super::reader::{Hands, Reader};
use crate::domain::report::Facts;
use crate::domain::{IssueGap, PostKind, Status, StoryDetails, StoryKey};
use crate::ports::{
    Ask, Fetched, Jira, LostPost, NewPost, NotPosted, OpenPost, PortError, Posted, RankMove,
    Refusal, SprintMove, StatusMove, Unplanned,
};

const NO_ACTIVITY: &str = "cruisectl can't read yet what you did in your issues. Look at them on \
                           GitHub.";

/// The issues of some repos, with one login.
#[derive(Debug)]
pub struct Issues {
    client: Client,
    /// With their owners, such as `shop/pay`.
    repos: Vec<String>,
    /// With its owner and number, such as `shop/7`.
    project: Option<String>,
    kept: Mutex<Kept>,
    preview: Preview,
    /// The user wants to see what is there now.
    is_urgent: AtomicBool,
}

/// What is known from earlier looks.
#[derive(Debug, Default)]
struct Kept {
    lists: Lists,
    plan: Option<Look<Plan>>,
    given: Given,
}

impl Issues {
    pub fn new(client: Client, repos: Vec<String>) -> Self {
        Self {
            client,
            repos,
            project: None,
            kept: Mutex::default(),
            preview: Preview::default(),
            is_urgent: AtomicBool::default(),
        }
    }

    /// Shows the board of this Project, such as `shop/7`, with all its issues, also those
    /// of other repos. The repos are for a login that may not read the Project.
    #[must_use]
    pub fn with_project(mut self, project: String) -> Self {
        self.project = Some(project);
        self
    }

    /// Whether the issues of this repo can be read, for the setup.
    pub async fn check_repo(&self, repo: &str) -> Result<(), Failed> {
        let reader = self.reader();
        let all = list::All {
            on: &reader,
            preview: &self.preview,
            repos: &self.repos,
        };
        all.check(repo).await
    }

    /// The same for the Project, if there is one.
    pub async fn check_project(&self) -> Result<(), Failed> {
        let Some(name) = &self.project else {
            return Ok(());
        };
        let project = Project {
            on: &self.reader(),
            preview: &self.preview,
            name,
        };
        project.check().await
    }

    /// What has the order and the sprints, if there is anything.
    fn to_plan<'a>(&'a self, on: &'a Reader) -> Option<Project<'a>> {
        Some(Project {
            on,
            preview: &self.preview,
            name: self.project.as_ref()?,
        })
    }

    fn reader(&self) -> Reader {
        Reader::new(self.client.clone())
    }
}

#[async_trait]
impl Jira for Issues {
    async fn fetch(&self, ask: &Ask) -> Result<Fetched, PortError> {
        let mut kept = self.kept.lock().await;
        let is_urgent = self.is_urgent.swap(false, Ordering::Relaxed);
        let reader = self.reader();
        let mut problem = None;
        if let Some(name) = &self.project {
            let project = Project {
                on: &reader,
                preview: &self.preview,
                name,
            };
            match project.fetch(ask, is_urgent, &mut kept.plan).await {
                Ok(fetched) => return Ok(kept.given.answer(fetched, ask.whole)),
                Err(error) if is_closed_to_us(&error) => problem = Some(about(name, &error)),
                Err(error @ Failed::Refused(_)) => {
                    return Err(PortError::Refused(about(name, &error)));
                }
                Err(error) => return Err(error.into()),
            }
            if let Some(problem) = problem.take_if(|_| self.repos.is_empty()) {
                return Err(PortError::Refused(problem));
            }
        }
        let all = list::All {
            on: &reader,
            preview: &self.preview,
            repos: &self.repos,
        };
        let fetched = all.fetch(ask, is_urgent, &mut kept.lists).await;
        let mut fetched = fetched.map_err(|error| match &problem {
            Some(problem) => error.after(problem),
            None => error,
        })?;
        let instead = "Until that works, the board shows the issues of your repos.";
        fetched
            .problems
            .extend(problem.map(|problem| format!("{problem} {instead}")));
        Ok(kept.given.answer(fetched, ask.whole))
    }

    async fn details(
        &self,
        key: &StoryKey,
        known_comments: Option<u64>,
    ) -> Result<StoryDetails, PortError> {
        let reader = self.reader().for_user();
        Ok(one::read(&reader, &self.preview, key, known_comments).await?)
    }

    async fn activity(&self, _: Range<Timestamp>) -> Result<Facts, PortError> {
        Err(PortError::Refused(NO_ACTIVITY.into()))
    }

    async fn move_story(&self, change: &StatusMove) -> Result<Status, PortError> {
        let hands = Hands::new(&self.client, &self.client.me().id);
        moves::make(&hands, &self.preview, self.project.as_deref(), change).await
    }

    async fn rank(&self, change: &RankMove) -> Result<(), PortError> {
        let hands = Hands::new(&self.client, &self.client.me().id);
        let reader = hands.reader();
        let project = self.to_plan(&reader).ok_or_else(no_plan)?;
        order::rank(&hands, &project, change).await
    }

    async fn set_sprint(&self, change: &SprintMove) -> Result<Vec<Refusal>, Unplanned> {
        let hands = Hands::new(&self.client, &self.client.me().id);
        let reader = hands.reader();
        let project = self.to_plan(&reader).ok_or_else(no_plan)?;
        order::set_sprint(&hands, &project, change).await
    }

    async fn open_post(&self, key: &StoryKey, kind: &PostKind) -> Result<OpenPost, PortError> {
        Ok(talk::open(&self.reader().for_user(), key, kind).await?)
    }

    async fn post(&self, post: &NewPost) -> Result<Posted, NotPosted> {
        let hands = Hands::new(&self.client, &self.client.me().id);
        talk::post(&hands, post).await
    }

    async fn find_post(&self, lost: &LostPost) -> Result<Option<Posted>, PortError> {
        Ok(talk::find(&self.reader().for_user(), lost).await?)
    }

    fn try_login_again(&self) {
        self.client.try_login_again();
        self.preview.look_again();
        self.is_urgent.store(true, Ordering::Relaxed);
    }
}

impl Failed {
    /// Says this problem first. What concerns the whole login says enough by itself.
    fn after(self, problem: &str) -> Self {
        let both = |text: &dyn std::fmt::Display| format!("{problem} {text}");
        match self {
            Self::NoAnswer(text) => Self::NoAnswer(both(&text)),
            Self::NotFound | Self::MissingRight { .. } | Self::Refused(_) | Self::Unreadable(_) => {
                Self::Refused(both(&self))
            }
            other => other,
        }
    }
}

/// Whether this login surely can't read the Project. After every other error it can work
/// the next time, and until then the board stays as it is.
fn is_closed_to_us(error: &Failed) -> bool {
    matches!(
        error,
        Failed::NotFound | Failed::MissingRight { .. } | Failed::Sso { .. }
    )
}

/// Why this part of an answer can be wrong, if anything that GitHub says can be about it.
fn why(missing: Option<&Missing>, path: &str) -> Option<Failed> {
    match missing? {
        Missing::Items => Some(Failed::Sso { link: None }),
        Missing::Denied(_) => refused(missing, path),
    }
}

/// Why something that is there lacks this part. That whole items are left out is no reason.
/// An error without a place, or with one above this, can be about all that is in there.
fn refused(missing: Option<&Missing>, path: &str) -> Option<Failed> {
    let is_in = |one: &str, other: &str| {
        let rest = one.strip_prefix(other);
        rest.is_some_and(|rest| other.is_empty() || rest.is_empty() || rest.starts_with('.'))
    };
    let Missing::Denied(all) = missing? else {
        return None;
    };
    let mut all = all.iter();
    let found = all.find(|it| is_in(path, &it.path) || is_in(&it.path, path));
    found.map(|denied| denied.why.clone())
}

/// The same as [`why`] in words.
fn reason(missing: Option<&Missing>, path: &str) -> Option<String> {
    why(missing, path).map(|why| why.to_string())
}

fn no_plan() -> PortError {
    PortError::NotSent(IssueGap::Plan.why().into())
}

#[cfg(test)]
mod tests;
