//! What the slides for the demo of a sprint can be about.
//!
//! Jira says which stories are finished, and what each of them promises. Their pull requests
//! and the agents that worked on them come from the same places as a report.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{StreamExt as _, stream};
use tokio::time::{Instant, timeout_at};

use super::board::Board;
use super::from_works::Works;
use super::past::Past;
use super::{KnownPrs, from_log, from_works, is_same_pr, pr_of};
use crate::domain::report::{MOST_DAYS, Missing, Period, ReportOf, StoryLine, Unread};
use crate::domain::slides::{DemoMaterial, DemoStory, PrLine, StoryState};
use crate::domain::{PrId, Snapshot, SprintContents, StoryKey, is_done};
use crate::engine::Engine;
use crate::engine::details::LOGIN_CHANGED;
use crate::engine::linking::Links;
use crate::ports::{GitHubActivity, Jira, LOOK_LIMIT};

/// Of finished stories. Each is a question to Jira.
const MOST_READ: usize = 30;
const AT_ONCE: usize = 3;
/// For the criteria of all stories together.
const READ_LIMIT: Duration = Duration::from_secs(20);
/// How many keys a gap names.
const MOST_NAMED: usize = 5;

const NO_BOARD: &str = "The board isn't here yet. Sync, and try again.";
const TOO_MANY: &str = "cruisectl reads only the first 30 finished stories in full.";
const NO_ANSWER: &str = "Jira didn't answer in time.";
const NO_DAY: &str = "This is not the list of a sprint. These are the finished stories on the \
    board that changed since the first of these days. Some can be older, and Jira can hide some.";

impl Engine {
    /// Nothing of it is kept. The error is for the user.
    pub(in crate::engine) async fn demo_material(
        &self,
        of: ReportOf,
    ) -> Result<DemoMaterial, String> {
        let (jira, login, _) = self.jira_of_now();
        let github_login = *self.github_logins().borrow();
        let is_same_login = || {
            let is_same = *self.logins().borrow() == login;
            is_same && *self.github_logins().borrow() == github_login
        };
        let (period, is_cut) = self.period_of(of.clone(), &jira, login).await?;
        let time = period.to_read();
        let ask_github = {
            let (github, time) = (self.ports().github.clone(), time.clone());
            async move { github.activity(time).await }
        };
        let beside = async {
            let on_github = self.ask_github_for_user(github_login, ask_github);
            Ok(tokio::join!(on_github, self.past(time.start)))
        };
        let stories = self.stories_of(&of, &period, &jira, login);
        // Without stories, nobody waits for the rest.
        let (mut material, (on_github, past)) = tokio::try_join!(stories, beside)?;
        if !is_same_login() {
            return Err(LOGIN_CHANGED.into());
        }
        let (past, problem) = match past {
            Ok(past) => (past, None),
            Err(why) => (Past::default(), Some(why)),
        };
        let shown = self.subscribe().borrow().clone();
        let state = self.lock();
        let board = Board::of(&state);
        let works = from_works::read(&past, &board, &time);
        let logged = from_log::read(&past.log, &board, &time);
        let agents = works.traces.iter().filter_map(|trace| trace.story.as_ref());
        let agents: HashSet<&StoryKey> = agents
            .chain(logged.live.iter().map(|live| &live.story))
            .collect();
        let mut unread = Vec::new();
        if is_cut {
            let why = format!("Only those of the last {MOST_DAYS} days of the sprint were read.");
            unread.push(gap(Missing::PullRequests, why));
        }
        let on_github = on_github.unwrap_or_else(|why| {
            unread.push(gap(Missing::PullRequests, why));
            GitHubActivity::default()
        });
        let mut prs = prs_of(&material, &shown, &on_github, &works, &state.links);
        for story in &mut material.stories {
            story.by_agent = agents.contains(&story.story.key);
            story.prs = prs.remove(&story.story.key).unwrap_or_default();
        }
        let of_github = on_github.facts.unread.into_iter();
        unread.extend(of_github.filter(|unread| unread.what == Missing::PullRequests));
        let of_past = past.log_problems.into_iter().chain(past.work_problems);
        unread.extend(
            of_past
                .chain(problem)
                .map(|why| gap(Missing::WhoDidIt, why)),
        );
        let of_works = works.unread.into_iter().chain(logged.unread);
        unread.extend(of_works.filter(|unread| unread.what == Missing::WhoDidIt));
        for unread in unread {
            if !material.unread.contains(&unread) {
                material.unread.push(unread);
            }
        }
        Ok(material)
    }

    /// Without what only GitHub and this computer know.
    async fn stories_of(
        &self,
        of: &ReportOf,
        period: &Period,
        jira: &Arc<dyn Jira>,
        login: u64,
    ) -> Result<DemoMaterial, String> {
        let mut material = match of {
            ReportOf::Sprint(id, _) => {
                let (jira, id) = (jira.clone(), *id);
                let ask = async move { jira.sprint_contents(id).await };
                let contents = self.read_jira_within(LOOK_LIMIT, login, ask).await;
                let site = Board::of(&self.lock()).site;
                in_sprint(contents.map_err(|why| why.to_string())?, site.as_deref())
            }
            ReportOf::Days(_) => {
                let site = Board::of(&self.lock()).site;
                let shown = self.subscribe().borrow().clone();
                on_board(&shown, period, site.as_deref())?
            }
        };
        self.read_criteria(&mut material, jira, login).await;
        Ok(material)
    }

    /// Those of the finished stories. The others get no slide.
    async fn read_criteria(&self, material: &mut DemoMaterial, jira: &Arc<dyn Jira>, login: u64) {
        let stories = material.stories.iter();
        let finished = stories.filter(|candidate| candidate.state == StoryState::Done);
        let mut keys: Vec<StoryKey> = finished.map(|x| x.story.key.clone()).collect();
        let too_many = keys.split_off(keys.len().min(MOST_READ));
        let ask = |key: StoryKey| {
            let (jira, asked) = (jira.clone(), key.clone());
            let ask = async move { jira.details(&asked, None).await };
            async move { (key, self.read_jira_within(READ_LIMIT, login, ask).await) }
        };
        let mut answers = stream::iter(keys.clone())
            .map(ask)
            .buffer_unordered(AT_ONCE);
        let until = Instant::now() + READ_LIMIT;
        let mut found = HashMap::new();
        while let Ok(Some((key, story))) = timeout_at(until, answers.next()).await {
            let criteria = story.map(|story| story.criteria);
            found.insert(key, criteria.map_err(|why| why.to_string()));
        }
        drop(answers);

        let mut failed: Vec<(StoryKey, String)> = Vec::new();
        for key in keys {
            match found.remove(&key) {
                Some(Ok(criteria)) => {
                    let mut stories = material.stories.iter_mut();
                    if let Some(candidate) = stories.find(|x| x.story.key == key) {
                        candidate.criteria = criteria;
                    }
                }
                Some(Err(why)) => failed.push((key, why)),
                None => failed.push((key, NO_ANSWER.into())),
            }
        }
        if let Some((_, first)) = failed.first() {
            let is_same = failed.iter().all(|(_, why)| why == first);
            let why = if is_same {
                first.clone()
            } else {
                format!("The first of them: {first}")
            };
            let keys = failed.iter().map(|(key, _)| key);
            material.unread.push(Unread {
                place: Some(named(keys)),
                ..gap(Missing::Criteria, why)
            });
        }
        if !too_many.is_empty() {
            material.unread.push(Unread {
                place: Some(named(too_many.iter())),
                ..gap(Missing::Criteria, TOO_MANY.into())
            });
        }
    }
}

fn gap(what: Missing, why: String) -> Unread {
    Unread {
        what,
        place: None,
        why,
    }
}

/// Such as `PAY-1, PAY-2 and 3 more`.
fn named<'a>(keys: impl ExactSizeIterator<Item = &'a StoryKey>) -> String {
    let more = keys.len().saturating_sub(MOST_NAMED);
    let keys: Vec<&str> = keys.take(MOST_NAMED).map(|key| key.0.as_str()).collect();
    let keys = keys.join(", ");
    match more {
        0 => keys,
        more => format!("{keys} and {more} more"),
    }
}

fn line(key: &StoryKey, title: &str, site: Option<&str>) -> StoryLine {
    StoryLine {
        key: key.clone(),
        title: Some(title.into()),
        link: site.map(|site| format!("https://{site}/browse/{key}")),
    }
}

fn state(is_done: bool) -> StoryState {
    if is_done {
        StoryState::Done
    } else {
        StoryState::Open
    }
}

fn in_sprint(contents: SprintContents, site: Option<&str>) -> DemoMaterial {
    let SprintContents {
        sprint,
        items,
        mut facts,
    } = contents;
    let stories = items.into_iter().filter(|item| item.sub_task_of.is_none());
    let stories = stories.map(|item| {
        let facts = facts.remove(&item.key).unwrap_or_default();
        DemoStory {
            story: line(&item.key, &item.title, site),
            kind: facts.kind,
            points: facts.points,
            criteria: Vec::new(),
            epic: facts.epic,
            prs: Vec::new(),
            by_agent: false,
            state: state(item.is_done),
        }
    });
    DemoMaterial {
        title: sprint.name,
        goal: Some(sprint.goal).filter(|goal| !goal.trim().is_empty()),
        stories: stories.collect(),
        unread: Vec::new(),
    }
}

/// For boards without sprints. Nobody has a list of what was finished on some days.
fn on_board(shown: &Snapshot, period: &Period, site: Option<&str>) -> Result<DemoMaterial, String> {
    if shown.columns.is_empty() {
        return Err(NO_BOARD.into());
    }
    let active = shown.sprints.iter().filter(|sprint| sprint.active);
    let active: Vec<u64> = active.map(|sprint| sprint.id).collect();
    let is_now = |sprint: Option<u64>| {
        !shown.board.has_sprints() || sprint.is_some_and(|sprint| active.contains(&sprint))
    };
    let mut stories: Vec<_> = shown
        .stories
        .iter()
        .filter(|story| story.sub_task_of.is_none() && !shown.is_in_backlog(story))
        .filter(|story| is_now(story.sprint))
        .filter(|story| {
            let is_old = story.updated.is_some_and(|at| at < period.starts());
            !(is_old && is_done(shown, story))
        })
        .collect();
    stories.sort_by_key(|story| story.rank);
    let stories = stories.into_iter().map(|story| DemoStory {
        story: line(&story.key, &story.title, site),
        kind: story.kind.clone(),
        points: story.points,
        criteria: Vec::new(),
        epic: None,
        prs: Vec::new(),
        by_agent: false,
        state: state(is_done(shown, story)),
    });
    Ok(DemoMaterial {
        title: String::new(),
        goal: None,
        stories: stories.collect(),
        unread: vec![gap(Missing::Something, NO_DAY.into())],
    })
}

/// Those that anybody here knows of: on the board, of the user, and of agents.
fn prs_of(
    material: &DemoMaterial,
    shown: &Snapshot,
    on_github: &GitHubActivity,
    works: &Works,
    links: &Links,
) -> HashMap<StoryKey, Vec<PrLine>> {
    let stories = material.stories.iter();
    let keys: HashSet<StoryKey> = stories.map(|x| x.story.key.clone()).collect();
    let on_board = shown.prs.iter();
    let on_board = on_board.filter_map(|pr| Some((pr.story.clone()?, &pr.id, Some(&pr.url))));
    let page = |id: &PrId| {
        let mut items = on_github.facts.items.iter();
        let item = items.find(|item| {
            item.link.is_some() && pr_of(&item.done).is_some_and(|pr| is_same_pr(pr, id))
        });
        item.and_then(|item| item.link.as_ref())
    };
    let known = KnownPrs::new(&on_github.prs, &works.traces, &keys, links);
    let mine = known.0.iter();
    let mine = mine.filter_map(|pr| Some((pr.story.clone()?, &pr.pr.id, page(&pr.pr.id))));
    let of_agents = works.traces.iter();
    let of_agents = of_agents.filter_map(|trace| {
        let pr = trace.pr.as_ref()?;
        Some((trace.story.clone()?, pr, page(pr)))
    });
    let mut prs: HashMap<StoryKey, Vec<PrLine>> = HashMap::new();
    for (story, pr, link) in on_board.chain(mine).chain(of_agents) {
        let prs = prs.entry(story).or_default();
        if !prs.iter().any(|known| is_same_pr(&known.pr, pr)) {
            prs.push(PrLine {
                pr: pr.clone(),
                link: link.cloned(),
            });
        }
    }
    prs
}
