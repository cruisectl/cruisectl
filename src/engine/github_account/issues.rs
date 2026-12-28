//! Issues as the stories. They come over the connection of everything else on GitHub, so
//! that both share one login and one limit.

// The port would give a default answer for a method that is forgotten here.
#![deny(clippy::missing_trait_methods)]

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use async_trait::async_trait;
use jiff::Timestamp;
use uuid::Uuid;

use super::{GitHubAccount, Link, Login, Settings};
use crate::config::IssuesConfig;
use crate::domain::report::Facts;
use crate::domain::{
    BoardId, Changed, Created, Denied, HistoryMark, IssueId, JiraAccount, Landed, NewStory,
    OpenStory, PostKind, SprintContents, SprintFacts, SprintStory, Status, StoryChange,
    StoryDetails, StoryForm, StoryKey,
};
use crate::engine::settings_file::Look;
use crate::github::Issues;
use crate::ports::{
    AccountNow, Ask, Current, Fetched, Jira, LostPost, NewPost, NewSprint, NotPosted, OpenPost,
    PortError, Posted, RankMove, Refusal, SprintMove, SprintStart, StatusMove, StoryWays,
    Unplanned,
};

/// The issues of one connection. They stay until the settings name others, since they know
/// what was read before.
#[derive(Default)]
pub(super) struct LinkIssues(StdMutex<Option<(IssuesConfig, Arc<Issues>)>>);

impl Link {
    fn issues_of(&self, config: &IssuesConfig) -> Arc<Issues> {
        let mut known = self.issues.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((of, issues)) = &*known
            && of == config
        {
            return issues.clone();
        }
        let issues = Issues::new(self.connected.client.clone(), config.repos.clone());
        let issues = Arc::new(match &config.project {
            Some(project) => issues.with_project(project.clone()),
            None => issues,
        });
        *known = Some((config.clone(), issues.clone()));
        issues
    }
}

impl GitHubAccount {
    pub(in crate::engine) fn can_have_stories(&self) -> bool {
        self.access.with_issues
    }

    /// Takes the settings of now if they say something else about where the stories are from.
    /// A login that both have in common stays.
    pub(in crate::engine) fn look_for_stories(&self) {
        if !self.can_have_stories() {
            return;
        }
        let settings = self.access.settings(Look::Changed);
        let has_issues = |of: &Settings| of.as_ref().is_ok_and(|x| x.issues.is_some());
        let mut login = self.login();
        if has_issues(&settings) != has_issues(&login.settings()) {
            *login = Login::new(&self.access, settings);
        }
    }

    /// `None` if the stories are from somewhere else.
    pub(in crate::engine) fn stories(&self) -> Option<Arc<dyn Jira>> {
        if !self.can_have_stories() {
            return None;
        }
        let login = self.login_now();
        let settings = login.settings().ok()?;
        let config = settings.issues?;
        Some(Arc::new(GitHubStories {
            site: settings.github.host,
            user: settings.github.user,
            link: login.link_now(),
            login,
            config,
        }))
    }
}

/// One login, which never becomes that of another account.
struct GitHubStories {
    login: Arc<Login>,
    config: IssuesConfig,
    site: String,
    user: Option<String>,
    /// `None` if nobody was connected when somebody wanted this.
    link: Option<Arc<Link>>,
}

impl GitHubStories {
    /// Without a connection, nobody knows whose login it will be. So nothing is sent, and
    /// nothing is read that would be shown as the board.
    async fn ask<T, E: From<PortError>>(
        &self,
        ask: impl AsyncFnOnce(&Issues) -> Result<T, E>,
    ) -> Result<T, E> {
        let Some(link) = &self.link else {
            return Err(self.login.why_not_connected().into());
        };
        ask(&link.issues_of(&self.config)).await
    }

    /// For a user who waits for one story, which is the same for every login. This connects
    /// first.
    async fn look<T>(
        &self,
        ask: impl AsyncFnOnce(&Issues) -> Result<T, PortError>,
    ) -> Result<T, PortError> {
        let link = match &self.link {
            Some(link) => Ok(link.clone()),
            None => self.login.connected().await,
        };
        let result = match link {
            Ok(link) => ask(&link.issues_of(&self.config)).await,
            Err(error) => Err(error),
        };
        self.login.noted(result)
    }

    /// The same as [`Self::ask`], and a login that GitHub refuses is noted.
    async fn call<T>(
        &self,
        ask: impl AsyncFnOnce(&Issues) -> Result<T, PortError>,
    ) -> Result<T, PortError> {
        self.login.noted(self.ask(ask).await)
    }
}

#[async_trait]
impl Jira for GitHubStories {
    async fn fetch(&self, ask: &Ask) -> Result<Fetched, PortError> {
        self.call(async |issues| issues.fetch(ask).await).await
    }

    async fn details(&self, key: &StoryKey, known: Option<u64>) -> Result<StoryDetails, PortError> {
        self.look(async |issues| issues.details(key, known).await)
            .await
    }

    async fn move_story(&self, change: &StatusMove) -> Result<Status, PortError> {
        self.call(async |issues| issues.move_story(change).await)
            .await
    }

    async fn story_ways(&self, key: &StoryKey) -> Result<StoryWays, PortError> {
        self.call(async |issues| issues.story_ways(key).await).await
    }

    async fn rank(&self, change: &RankMove) -> Result<(), PortError> {
        self.call(async |issues| issues.rank(change).await).await
    }

    async fn set_sprint(&self, change: &SprintMove) -> Result<Vec<Refusal>, Unplanned> {
        let result = self.ask(async |issues| issues.set_sprint(change).await);
        result.await.map_err(|Unplanned { error, refused }| {
            let noted = self.login.noted::<()>(Err(error.clone()));
            Unplanned {
                error: noted.err().unwrap_or(error),
                refused,
            }
        })
    }

    async fn form(
        &self,
        project: Option<&str>,
        kind: Option<&str>,
    ) -> Result<StoryForm, PortError> {
        self.call(async |issues| issues.form(project, kind).await)
            .await
    }

    async fn create(&self, story: &NewStory) -> Result<Created, PortError> {
        self.call(async |issues| issues.create(story).await).await
    }

    async fn estimate(&self, id: &IssueId, points: f32) -> Result<(), PortError> {
        self.call(async |issues| issues.estimate(id, points).await)
            .await
    }

    async fn relate(&self, id: &IssueId, to: &StoryKey) -> Result<(), PortError> {
        self.call(async |issues| issues.relate(id, to).await).await
    }

    async fn find_created(
        &self,
        project: &str,
        marks: &[Uuid],
        since: Timestamp,
    ) -> Result<Option<(Uuid, Created)>, PortError> {
        self.call(async |issues| issues.find_created(project, marks, since).await)
            .await
    }

    async fn take_back(&self, key: &StoryKey, mark: Uuid, is_sure: bool) -> Result<(), PortError> {
        self.call(async |issues| issues.take_back(key, mark, is_sure).await)
            .await
    }

    async fn open_story(&self, key: &StoryKey) -> Result<OpenStory, PortError> {
        self.look(async |issues| issues.open_story(key).await).await
    }

    async fn edit_story(&self, change: &StoryChange) -> Result<Changed, PortError> {
        self.call(async |issues| issues.edit_story(change).await)
            .await
    }

    async fn history_mark(&self, key: &StoryKey) -> Result<Option<HistoryMark>, PortError> {
        self.call(async |issues| issues.history_mark(key).await)
            .await
    }

    async fn find_change(&self, change: &StoryChange) -> Result<Landed, PortError> {
        self.call(async |issues| issues.find_change(change).await)
            .await
    }

    async fn open_post(&self, key: &StoryKey, kind: &PostKind) -> Result<OpenPost, PortError> {
        self.look(async |issues| issues.open_post(key, kind).await)
            .await
    }

    async fn post(&self, post: &NewPost) -> Result<Posted, NotPosted> {
        let sent = self.call(async |issues| match issues.post(post).await {
            Err(NotPosted::Error(error)) => Err(error),
            sent => Ok(sent),
        });
        sent.await?
    }

    async fn find_post(&self, lost: &LostPost) -> Result<Option<Posted>, PortError> {
        self.call(async |issues| issues.find_post(lost).await).await
    }

    async fn sprints(&self) -> Result<Vec<SprintFacts>, PortError> {
        self.call(async |issues| issues.sprints().await).await
    }

    async fn sprint(&self, id: u64) -> Result<SprintFacts, PortError> {
        self.call(async |issues| issues.sprint(id).await).await
    }

    async fn sprint_contents(&self, id: u64) -> Result<SprintContents, PortError> {
        self.call(async |issues| issues.sprint_contents(id).await)
            .await
    }

    async fn sprint_stories(
        &self,
        sprint: u64,
        closed: Option<Timestamp>,
    ) -> Result<Vec<SprintStory>, PortError> {
        self.call(async |issues| issues.sprint_stories(sprint, closed).await)
            .await
    }

    async fn criteria(
        &self,
        stories: &[StoryKey],
    ) -> Result<HashMap<StoryKey, Vec<String>>, PortError> {
        self.call(async |issues| issues.criteria(stories).await)
            .await
    }

    async fn denied(&self, projects: &[String]) -> Result<Vec<Denied>, PortError> {
        self.call(async |issues| issues.denied(projects).await)
            .await
    }

    async fn activity(&self, time: Range<Timestamp>) -> Result<Facts, PortError> {
        self.call(async |issues| issues.activity(time.clone()).await)
            .await
    }

    async fn create_sprint(&self, sprint: &NewSprint) -> Result<(), PortError> {
        self.call(async |issues| issues.create_sprint(sprint).await)
            .await
    }

    async fn start_sprint(&self, start: &SprintStart) -> Result<(), PortError> {
        self.call(async |issues| issues.start_sprint(start).await)
            .await
    }

    async fn drop_from_sprint(
        &self,
        sprint: u64,
        stories: &[IssueId],
    ) -> Result<Vec<IssueId>, PortError> {
        self.call(async |issues| issues.drop_from_sprint(sprint, stories).await)
            .await
    }

    async fn close_sprint(&self, sprint: &SprintFacts) -> Result<(), PortError> {
        self.call(async |issues| issues.close_sprint(sprint).await)
            .await
    }

    fn current(&self) -> Current {
        let board = BoardId::of_issues(self.config.project.as_deref());
        let site = self.site.clone();
        let account = match &self.link {
            Some(link) => AccountNow::Known(JiraAccount {
                site,
                email: link.connected.me.name.clone(),
                board,
            }),
            None => AccountNow::Unnamed {
                site,
                user: self.user.clone(),
                board,
            },
        };
        // On the board of a Project, there can be issues of any repo.
        let repos = (self.config.project.is_none()).then(|| self.config.repos.clone());
        Current {
            account,
            jira: None,
            repos,
        }
    }

    async fn prepare(&self) {
        // What went wrong stays there for the fetch.
        self.login.try_to_connect().await;
    }

    /// The [`GitHubAccount`] takes another one.
    fn login_changed(&self) {}

    /// The same as above, but the lists are read again soon.
    fn try_login_again(&self) {
        if let Some(link) = &self.link {
            link.issues_of(&self.config).try_login_again();
        }
    }
}

#[cfg(test)]
pub(in crate::engine) mod tests;
