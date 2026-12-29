//! The story of a work and what its agent may use, both as they are now.

use std::collections::HashSet;
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use tokio::time::sleep;

use super::ReadSettings;
use super::criteria::Criteria;
use super::folders::repo_in;
use super::requests::{agent_of, agents_of, model_for, model_of, program_of, stays_here};
use super::reviewer::reviewer_of;
use super::settings::{Reader, copilot_effort};
use crate::agent::local_model;
use crate::ai::{Choice, Program};
use crate::clean::clean;
use crate::config::{Config, RepoConfig};
use crate::domain::work::{Step, WorkId};
use crate::domain::{JiraAccount, OwnTaskKind, StoryDetails, StoryKey, StoryService, Unread};
use crate::engine::Engine;
use crate::engine::core::WeakEngine;
use crate::engine::create::{leave_out_titles, may_read_all};
use crate::engine::details::NoStory;
use crate::engine::works::{Failure, Means, PrMeans, Sources, no_kind};
use crate::store::SavedWork;

/// Between two tries to read a story, each twice as long as the one before. That gives
/// Jira about five minutes, so that a short outage costs no try of the step.
const FIRST_PAUSE: Duration = Duration::from_secs(5);
const PAUSES: u32 = 6;

/// How often to look for the board after a start, also for about five minutes.
const KIND_PAUSE: Duration = Duration::from_secs(1);
const KIND_LOOKS: u32 = 5 * 60;

const NOT_ON_BOARD: &str =
    "The story isn't on this board now, so nobody knows its acceptance criteria.";

const LOST_TASK: &str = "What this work is about can't be read any more. Drop it";

pub(in crate::engine) struct Now {
    engine: WeakEngine,
    settings: Reader,
    criteria: Criteria,
}

impl Now {
    pub fn new(engine: &Engine, settings: ReadSettings) -> Self {
        Self {
            engine: engine.weak(),
            settings: Reader::new(settings),
            criteria: Criteria::default(),
        }
    }

    /// As the board shows it. If it doesn't have the story, as it was at the handover, and
    /// nothing if nobody saved that. `None` as long as Jira hasn't told what is on it.
    fn kind_now(&self, saved: &SavedWork) -> Result<Option<String>, Failure> {
        let engine = self.engine.upgrade().ok_or_else(stopping)?;
        let snapshot = engine.updates().borrow();
        let ours = saved.beside.account.as_ref();
        let from_the_start = || kind_before(saved).unwrap_or_default();
        if let Some(now) = &snapshot.account
            && !ours.is_some_and(|account| account.has_same_site(now))
        {
            return Ok(Some(from_the_start()));
        }
        let mut stories = snapshot.stories.iter();
        let story = stories.find(|story| story.key == saved.work.story);
        let kind = story.map(|story| story.kind.clone());
        Ok(kind.or_else(|| snapshot.synced_at.map(|_| from_the_start())))
    }

    async fn ask(&self, saved: &SavedWork) -> Result<Result<Box<StoryDetails>, NoStory>, Failure> {
        // Only for this call, so that a wait keeps no engine alive.
        let engine = self.engine.upgrade().ok_or_else(stopping)?;
        let account = saved.beside.account.as_ref();
        let story = engine.story_of(saved.work.story.clone(), account).await;
        if let Ok(story) = &story {
            self.criteria.learn(saved.work.id, story);
        }
        Ok(story)
    }

    /// Without the titles of other stories that an agent of this repo may not read.
    async fn readable(
        &self,
        saved: &SavedWork,
        mut story: Box<StoryDetails>,
    ) -> Result<Box<StoryDetails>, Failure> {
        let read = self.settings.read(true).await;
        let (config, _) = read.map_err(|why| Failure {
            again: true,
            ..question(&why)
        })?;
        moved_to(&config, saved, &story.key).map_err(|why| question(&why))?;
        let agents = agents_of(&config, &saved.work.repo);
        leave_out_titles(&config, &saved.work.story, &mut story, &agents);
        Ok(story)
    }

    /// When the story changed for the last time, as far as the board knows. Another site can
    /// have a story with the same key.
    fn updated(&self, saved: &SavedWork) -> Result<Option<Timestamp>, String> {
        let engine = self.engine.upgrade().ok_or_else(|| stopping().why)?;
        let snapshot = engine.updates().borrow();
        if let Some(works) = &snapshot.works {
            let mut ids: HashSet<WorkId> = works.iter().map(|work| work.id).collect();
            ids.insert(saved.work.id);
            self.criteria.keep(&ids);
        }
        let mut stories = snapshot.stories.iter();
        let story = stories.find(|story| story.key == saved.work.story);
        let is_same_site = snapshot.is_same_site(saved.beside.account.as_ref());
        let story = story.filter(|_| is_same_site);
        story
            .map(|story| story.updated)
            .ok_or_else(|| NOT_ON_BOARD.into())
    }
}

#[async_trait]
impl Sources for Now {
    async fn story(&self, saved: &SavedWork) -> Result<Box<StoryDetails>, Failure> {
        if let Some(task) = own_task(saved) {
            return task;
        }
        let mut pauses = (0..PAUSES).map(|time| FIRST_PAUSE * 2_u32.pow(time));
        loop {
            let unread = match self.ask(saved).await? {
                Ok(story) => return self.readable(saved, story).await,
                Err(NoStory::Unread(unread)) => unread,
                Err(NoStory::Elsewhere(now)) => return Err(question(&elsewhere(saved, &now))),
            };
            let pause = pauses.next().filter(|_| !unread.is_final);
            let Some(pause) = pause else {
                return Err(Failure {
                    again: !unread.is_final,
                    ..question(&not_read(&saved.work.story, &unread))
                });
            };
            sleep(pause).await;
        }
    }

    async fn criteria(&self, saved: &SavedWork) -> Result<Vec<String>, String> {
        if let Some(task) = own_task(saved) {
            let task = task.map_err(|failure| format!("{}.", failure.why))?;
            return Ok(task.criteria);
        }
        let id = saved.work.id;
        let updated = self.updated(saved)?;
        let turn = self.criteria.turn(id);
        let _turn = turn.lock().await;
        if let Some(known) = self.criteria.get(id, updated) {
            return known;
        }
        let story = self.ask(saved).await.map_err(|failure| failure.why)?;
        let why = match story {
            Ok(story) => return Ok(story.criteria),
            Err(NoStory::Elsewhere(now)) => elsewhere(saved, &now),
            Err(NoStory::Unread(unread)) => not_read(&saved.work.story, &unread),
        };
        let why = format!("{}.", question(&why).why);
        self.criteria.fail(id, why.clone());
        Err(why)
    }

    async fn kind(&self, saved: &SavedWork) -> Result<String, Failure> {
        if saved.work.story.own_task().is_some() {
            return Ok(OwnTaskKind::WORK_TYPE.into());
        }
        for _ in 0..KIND_LOOKS {
            if let Some(kind) = self.kind_now(saved)? {
                return Ok(kind);
            }
            // An answer without news wakes nobody who waits for a change of the board.
            sleep(KIND_PAUSE).await;
        }
        kind_before(saved).ok_or_else(|| Failure {
            again: true,
            ..question(&no_kind(&saved.work.story))
        })
    }

    async fn may_tell(&self, saved: &SavedWork, projects: &[String]) -> Result<bool, Failure> {
        let read = self.settings.read(true).await;
        let (config, _) = read.map_err(|why| Failure {
            again: true,
            ..question(&why)
        })?;
        let agents = agents_of(&config, &saved.work.repo);
        Ok(may_read_all(&config, projects, &agents))
    }

    async fn means(&self, saved: &SavedWork, step: Step) -> Result<Means, Failure> {
        let read = self.settings.read(true).await;
        let (config, settings) = read.map_err(|why| Failure {
            again: true,
            ..question(&why)
        })?;
        let name = &saved.work.repo;
        let story = &saved.work.story;
        let repo = repo_in(&config, name, story)?;
        let Some(agent) = &saved.beside.agent else {
            return Err(question(
                "Nobody knows which agent has this work. Drop it, and hand the story over again",
            ));
        };
        let agent = match step {
            step if step.is_by_reviewer() => reviewer_of(&config, repo, Some(story), agent),
            _ => agent_of(&config, repo, Some(agent)),
        };
        let agent = agent.map_err(|why| question(&why))?;
        let program = program_of(&agent).map_err(|why| question(&why))?;
        let model = model_for(&config, repo, Some(story), &agent);
        let model = model.map_err(|why| question(&why))?;
        if saved.beside.only_here && local_model(&agent, model.as_deref()).is_none() {
            return Err(question(&not_here(program, model.as_deref())));
        }
        let rules = settings.rules_for(saved);
        Ok(Means {
            choice: Choice {
                program,
                model,
                allowed: vec![program],
                services: Vec::new(),
                variables: Vec::new(),
            },
            rules,
            turns: config.of_loop.turns,
            test: repo.test.clone(),
            hides_key: hides_key(&config, name),
        })
    }

    async fn pr(&self, saved: &SavedWork) -> Result<PrMeans, Failure> {
        let read = self.settings.read(true).await;
        let (config, _) = read.map_err(|why| Failure {
            again: true,
            ..question(&why)
        })?;
        let name = &saved.work.repo;
        let repo = repo_in(&config, name, &saved.work.story)?;
        let agent = saved.beside.agent.as_deref();
        // It only names the model, and the step that asked for one has seen it work.
        let model = agent.and_then(|agent| model_of(&config, repo, agent).ok().flatten());
        let is_only_here = saved.beside.only_here || stays_here(&config, &saved.work.story);
        Ok(PrMeans {
            pattern: repo.pr_title.clone(),
            template: repo.pr_template.clone(),
            public_story: tells_everybody(&config, name),
            hides_key: hides_key(&config, name),
            copilot: copilot_effort(&config, name).filter(|_| !is_only_here),
            model,
        })
    }

    async fn ai_reviewers(&self) -> Result<Vec<String>, Failure> {
        let read = self.settings.read(true).await;
        let (config, _) = read.map_err(|why| Failure {
            again: true,
            ..question(&why)
        })?;
        Ok(config.github.ai_reviewers)
    }
}

/// What the work is about, if that is no story: then there is nothing to ask a service for.
/// `None` for a story.
fn own_task(saved: &SavedWork) -> Option<Result<Box<StoryDetails>, Failure>> {
    let key = &saved.work.story;
    key.own_task()?;
    let task = saved.beside.own_task.as_ref();
    let task = task.map(|task| Box::new(task.details(key)));
    Some(task.ok_or_else(|| question(LOST_TASK)))
}

/// The user is logged in to another site than the one of the story.
/// An issue can have moved to another repo since the handover, and what that one allows counts
/// from then on.
fn moved_to(config: &Config, saved: &SavedWork, now: &StoryKey) -> Result<(), String> {
    let asked = &saved.work.story;
    let repo_of = |key: &StoryKey| key.issue().map(|(repo, _)| repo.to_ascii_lowercase());
    let has_moved = repo_of(now).is_some_and(|new| repo_of(asked).is_some_and(|old| old != new));
    let Some(writer) = saved.beside.agent.as_deref().filter(|_| has_moved) else {
        return Ok(());
    };
    let moved = |why: &str| format!("{asked} is {} by now. {why}", clean(&now.0));
    // Copilot gets the code of a pull request if nobody has promised otherwise.
    if stays_here(config, now) && !saved.beside.only_here && !stays_here(config, asked) {
        return Err(moved(
            "Its issues may only go to models on this computer. Drop this work, and hand the \
             issue over again",
        ));
    }
    let repo = repo_in(config, &saved.work.repo, asked).map_err(|failure| failure.why)?;
    let reviewer = reviewer_of(config, repo, Some(asked), writer)?;
    for agent in [writer, &reviewer] {
        model_for(config, repo, Some(now), agent).map_err(|why| moved(&why))?;
    }
    Ok(())
}

fn elsewhere(saved: &SavedWork, now: &JiraAccount) -> String {
    let key = &saved.work.story;
    let (of, of_now) = (key.service(), StoryService::of(Some(now)));
    match &saved.beside.account {
        // The settings decide that, and no login.
        Some(_) if of != of_now => format!(
            "{key} is on {of}, but your stories come from {} now. Choose {of} again with \
             \"cruisectl setup\", then go on",
            of_now.name(),
            of = of.name()
        ),
        Some(account) => format!(
            "{key} is a story on {site}, but you are logged in to {}. Log in to {site} again, \
             then go on",
            now.site,
            site = account.site
        ),
        None if key.issue().is_some() => {
            format!("Nobody knows with which login {key} was read. Drop this work")
        }
        None => format!("Nobody knows on which Jira site {key} is. Drop this work"),
    }
}

fn not_read(key: &StoryKey, unread: &Unread) -> String {
    let of = key.service().name();
    format!("The story can't be read from {of}: {}", unread.why)
}

/// The kind of the story at the handover, if the board had one.
fn kind_before(saved: &SavedWork) -> Option<String> {
    saved.beside.kind.clone().filter(|kind| !kind.is_empty())
}

/// Whether the user lets everybody read about the stories of a repo. All its folders have
/// to say so, and one that is missing could be the stricter one.
pub(super) fn tells_everybody(config: &Config, repo: &str) -> bool {
    let is_it = |name: &str| name.eq_ignore_ascii_case(repo);
    let mut of_repo = config
        .repos
        .iter()
        .filter(|of| of.github.as_deref().is_some_and(is_it))
        .peekable();
    let is_missing = config.missing_repos.iter().any(|of| is_it(&of.github));
    of_repo.peek().is_some() && !is_missing && of_repo.all(|of| of.public_story)
}

/// Whether others must not read the keys of its stories. One of its folders is enough, also if
/// it is missing right now.
pub(in crate::engine) fn hides_key(config: &Config, repo: &str) -> bool {
    let is_it = |name: &str| name.eq_ignore_ascii_case(repo);
    let of_repo = |of: &&RepoConfig| of.github.as_deref().is_some_and(is_it);
    let mut found = config.repos.iter().filter(of_repo);
    let mut missing = config.missing_repos.iter().filter(|of| is_it(&of.github));
    found.any(|of| !of.story_key) || missing.any(|of| !of.story_key)
}

/// The settings can change while the story is at work, also because the disk of a folder is
/// connected again.
fn not_here(program: Program, model: Option<&str>) -> String {
    let model = model.map_or_else(String::new, |model| format!(", model {model}"));
    format!(
        "You handed this story over while only models on this computer would get your code. By \
         your settings of now, {}{model} would get it too. Change that in your settings, or drop \
         this work and hand the story over again",
        program.name()
    )
}

fn stopping() -> Failure {
    Failure {
        why: "cruisectl is stopping".into(),
        again: true,
    }
}

/// Nothing goes on before the user has done something.
fn question(why: &str) -> Failure {
    Failure {
        why: clean(why).trim_end_matches('.').into(),
        again: false,
    }
}
