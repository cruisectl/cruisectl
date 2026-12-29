//! Issues of GitHub as stories, for boards without Jira.
//!
//! They can be read, commented on and moved to another column. A Project can give them
//! columns, sprints, estimates and an order. Without one, GitHub has no sprints and no order
//! that somebody chose, so the newest issue comes first.

mod create;
mod edit;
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
use self::moves::ways;
use self::project::{Plan, Project, arrival, order};
use self::status::Preview;
use super::answer::Missing;
use super::client::Client;
use super::error::Failed;
use super::reader::{Hands, Reader};
use crate::clean::clean;
use crate::domain::report::Facts;
use crate::domain::{
    Changed, Created, HistoryMark, IssueGap, IssueId, Landed, NewStory, OpenStory, PostKind,
    StoryChange, StoryDetails, StoryForm, StoryKey,
};
use crate::ports::{
    Ask, Fetched, Jira, LostPost, LostStory, LostStoryFate, NewPost, NotPosted, OpenPost,
    PortError, Posted, RankMove, Refusal, SprintMove, StatusMove, StoryMoved, StoryWays, Unplanned,
};

const NO_REPO: &str = "The settings name no repo for new issues. Add one to repos, under [issues].";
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

    /// This repo for a new issue, if the settings have it.
    fn repo_of_new(&self, wanted: &str) -> Result<&str, PortError> {
        let mut repos = self.repos.iter();
        let found = repos.find(|repo| repo.eq_ignore_ascii_case(wanted));
        found.map(|repo| &**repo).ok_or_else(|| {
            let wanted = clean(wanted);
            PortError::Refused(format!(
                "The settings don't name {wanted} any more, under [issues]. Pick another repo."
            ))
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
                Err(error) if error.is_closed_to_us() => problem = Some(about(name, &error)),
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

    async fn move_story(&self, change: &StatusMove) -> Result<StoryMoved, PortError> {
        let hands = Hands::new(&self.client, &self.client.me().id);
        moves::make(&hands, &self.preview, self.project.as_deref(), change).await
    }

    async fn story_ways(&self, key: &StoryKey) -> Result<StoryWays, PortError> {
        let reader = self.reader().for_user();
        Ok(ways::read(&reader, &self.preview, self.project.as_deref(), key).await?)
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

    async fn form(
        &self,
        project: Option<&str>,
        kind: Option<&str>,
    ) -> Result<StoryForm, PortError> {
        let repos: Vec<&str> = match project {
            Some(project) => vec![self.repo_of_new(project)?],
            None => self.repos.iter().map(|repo| &**repo).collect(),
        };
        let reader = self.reader().for_user();
        let project = self.to_plan(&reader);
        // One repo that takes no issues must not stand in front of the others.
        let mut closed = Vec::new();
        for repo in repos {
            match create::form(&reader, project.as_ref(), repo, kind).await {
                Ok(form) => {
                    return Ok(StoryForm {
                        projects: self.projects().await?,
                        notes: closed.into_iter().chain(form.notes).collect(),
                        ..form
                    });
                }
                Err(Failed::Refused(why)) => closed.push(why),
                Err(error) if error.is_closed_to_us() => closed.push(format!("{repo}: {error}")),
                Err(error) => return Err(error.into()),
            }
        }
        if closed.is_empty() {
            closed.push(NO_REPO.into());
        }
        Err(PortError::Refused(closed.join(" ")))
    }

    async fn projects(&self) -> Result<Vec<String>, PortError> {
        let has_choice = self.repos.len() > 1;
        Ok(self.repos.iter().filter(|_| has_choice).cloned().collect())
    }

    async fn create(&self, story: &NewStory) -> Result<Created, PortError> {
        let repo = self.repo_of_new(&story.project)?;
        let hands = Hands::new(&self.client, &self.client.me().id);
        let reader = hands.reader();
        create::create(&hands, self.to_plan(&reader).as_ref(), repo, story).await
    }

    async fn estimate(&self, id: &IssueId, points: f32) -> Result<(), PortError> {
        let hands = Hands::new(&self.client, &self.client.me().id);
        let reader = hands.reader();
        let project = self.to_plan(&reader).ok_or_else(no_plan)?;
        arrival::estimate(&hands, &project, id, points).await
    }

    async fn find_created(&self, lost: &LostStory) -> Result<LostStoryFate, PortError> {
        let hands = Hands::new(&self.client, &self.client.me().id);
        let reader = hands.reader();
        // Also in a repo that the settings don't name any more.
        Ok(create::find(&hands, self.to_plan(&reader).as_ref(), lost).await?)
    }

    async fn open_story(&self, key: &StoryKey) -> Result<OpenStory, PortError> {
        let reader = self.reader().for_user();
        Ok(edit::open(&reader, self.to_plan(&reader).as_ref(), key).await?)
    }

    async fn edit_story(&self, change: &StoryChange) -> Result<Changed, PortError> {
        let hands = Hands::new(&self.client, &self.client.me().id);
        let reader = hands.reader();
        edit::change(&hands, self.to_plan(&reader).as_ref(), change).await
    }

    async fn history_mark(&self, key: &StoryKey) -> Result<Option<HistoryMark>, PortError> {
        Ok(edit::mark(&self.reader().for_user(), key).await?)
    }

    async fn find_change(&self, change: &StoryChange) -> Result<Landed, PortError> {
        let reader = self.reader().for_user();
        Ok(edit::find(&reader, self.to_plan(&reader).as_ref(), change).await?)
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

/// Why this part of an answer can be wrong, if anything that GitHub says can be about it.
fn why(missing: Option<&Missing>, path: &str) -> Option<Failed> {
    let is_short = missing?.lacks_items();
    refused(missing, path).or_else(|| is_short.then_some(Failed::Sso { link: None }))
}

/// Why something that is there lacks this part. That whole items are left out is no reason.
/// An error without a place, or with one above this, can be about all that is in there.
fn refused(missing: Option<&Missing>, path: &str) -> Option<Failed> {
    let is_in = |one: &str, other: &str| {
        let rest = one.strip_prefix(other);
        rest.is_some_and(|rest| other.is_empty() || rest.is_empty() || rest.starts_with('.'))
    };
    let Missing::Denied { parts, .. } = missing? else {
        return None;
    };
    let found = parts
        .iter()
        .find(|it| is_in(path, &it.path) || is_in(&it.path, path));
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
