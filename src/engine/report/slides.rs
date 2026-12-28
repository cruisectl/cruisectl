//! What the slides for the demo of a sprint can be about.
//!
//! Jira says which stories are finished, and what each of them promises. Their pull requests
//! and the agents that worked on them come from the same places as a report.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use jiff::Timestamp;

use super::board::Board;
use super::from_works::{Trace, Works};
use super::past::Past;
use super::same_repo::Names;
use super::{KnownPrs, from_log, from_works, here, is_same_pr};
use crate::domain::report::{Done, MOST_DAYS, Missing, Period, ReportOf, StoryLine, Unread};
use crate::domain::slides::{DemoMaterial, DemoStory, PrLine, StoryState};
use crate::domain::work::Phase;
use crate::domain::{
    Link, PrId, PrIssues, PrState, Snapshot, SprintFacts, SprintFinish, SprintState, SprintStory,
    Story, StoryKey, StoryService, is_done,
};
use crate::engine::Engine;
use crate::engine::details::LOGIN_CHANGED;
use crate::engine::linking::{LinkStories, Links};
use crate::ports::{ActivePr, GitHubActivity, Jira, LOOK_LIMIT, MergedPrs};

/// How many keys a gap names.
const MOST_NAMED: usize = 5;

const NO_BOARD: &str = "The board isn't here yet. Sync, and try again.";
const NOT_SHOWN: &str = "Jira doesn't show these stories right now.";
const NO_DAY: &str = "This is not the list of a sprint. These are the finished stories on the \
    board that changed since the first of these days. Some can be older, and some can be \
    missing, such as those that Jira hides.";

const CLOSES_UNREAD: &str = "GitHub didn't tell which issues some pull requests close, so these \
    can be missing here.";

/// Why nobody can say that a story is finished. The keys follow.
const NO_COLUMN: &str = "The board has no column for the status of";
const LATER: &str = "Only after the end of the sprint, somebody finished";
const UNCLEAR: &str = "Jira doesn't say whether these were finished when the sprint ended:";
const PENDING: &str = "Jira hasn't taken the last change yet of";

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
        let (sprint, (period, is_cut)) = match of {
            ReportOf::Days(period) => (None, (period, false)),
            ReportOf::Sprint(id, zone) => {
                let (sprint, period) = self.sprint_of(id, &here(&zone), &jira, login).await?;
                (Some(sprint), period)
            }
        };
        let time = period.to_read();
        let ask_github = {
            let (github, time) = (self.ports().github.clone(), time.clone());
            async move { github.merged_prs(time).await }
        };
        // Whatever their time: a story can be finished long after an agent worked on it.
        let past = async {
            match self.past(Timestamp::MIN).await {
                Ok(past) => (past, None),
                Err(why) => (Past::default(), Some(why)),
            }
        };
        let stories = async {
            match sprint {
                Some(sprint) => {
                    let stories = self.stories_of_sprint(sprint, &jira, login);
                    tokio::try_join!(stories, async { Ok(past.await) })
                }
                None => {
                    let past = past.await;
                    let stories = self.stories_of_days(&period, &past.0, &jira, login);
                    Ok((stories.await?, past))
                }
            }
        };
        let on_github = self.ask_github_for_user(github_login, ask_github);
        // Without stories, nobody waits for the rest.
        let ((mut material, (past, problem)), on_github) =
            tokio::try_join!(stories, async { Ok(on_github.await) })?;
        if !is_same_login() {
            return Err(LOGIN_CHANGED.into());
        }
        let shown = self.subscribe().borrow().clone();
        let state = self.lock();
        let board = Board::of(&state);
        let mut works = from_works::read(&past, &board, &time);
        let logged = from_log::read(&past.log, &board, &time);
        let mut unread = Vec::new();
        if is_cut {
            let why = format!("Only those of the last {MOST_DAYS} days of the sprint were read.");
            unread.push(gap(Missing::PullRequests, why));
        }
        let merged = on_github.unwrap_or_else(|why| {
            unread.push(gap(Missing::PullRequests, why));
            MergedPrs::default()
        });
        let stories = material.stories.iter().map(|x| x.story.key.clone());
        let stories = LinkStories::of(board.service, stories);
        let (mut prs, unlinked) = prs_of(&stories, &shown, &merged, &mut works, &state.links);
        unread.extend(unlinked);
        // A story that has moved to another project has another key there. Only Jira could tell
        // that, and it would have to be asked for every story that an agent ever worked on. So
        // such a story looks as if none had.
        let traces = works.traces.iter();
        let traces = traces.filter(|trace| has_built(trace, &shown, &merged));
        let agents: HashSet<StoryKey> = traces
            .filter_map(|trace| trace.story.as_ref())
            .chain(logged.live.iter().map(|live| &live.story))
            .cloned()
            .collect();
        for story in &mut material.stories {
            story.by_agent = agents.contains(&story.story.key);
            story.prs = prs.remove(&story.story.key).unwrap_or_default();
        }
        unread.extend(merged.unread);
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
    async fn stories_of_sprint(
        &self,
        sprint: SprintFacts,
        jira: &Arc<dyn Jira>,
        login: u64,
    ) -> Result<DemoMaterial, String> {
        let is_closed = sprint.state == SprintState::Closed;
        let closed = sprint.closed.or(sprint.ends).filter(|_| is_closed);
        let (jira, id) = (jira.clone(), sprint.id);
        let ask = async move { jira.sprint_stories(id, closed).await };
        let stories = self.read_jira_within(LOOK_LIMIT, login, ask).await;
        let stories = stories.map_err(|why| why.to_string())?;
        let board = Board::of(&self.lock());
        Ok(in_sprint(sprint, stories, &board))
    }

    /// For boards without sprints. Nobody has a list of what was finished on some days.
    async fn stories_of_days(
        &self,
        period: &Period,
        past: &Past,
        jira: &Arc<dyn Jira>,
        login: u64,
    ) -> Result<DemoMaterial, String> {
        let shown = self.subscribe().borrow().clone();
        let (board, failed) = {
            let state = self.lock();
            let failed = state.has_failed_sync().then(|| state.synced_at());
            (Board::of(&state), failed)
        };
        let logged = from_log::read(&past.log, &board, &period.to_read());
        let moved = logged.items.into_iter();
        let moved = moved.filter(|item| matches!(item.done, Done::Moved(_)));
        let moved: HashSet<StoryKey> = moved.filter_map(|item| item.story).collect();
        let mut material = on_board(&shown, period, &moved, &board)?;
        if let Some(at) = failed {
            material
                .unread
                .push(gap(Missing::Stories, old_board(board.service, at)));
        }

        let stories = material.stories.iter();
        let finished = stories.filter(|candidate| candidate.state == StoryState::Done);
        // The others get no slide.
        let keys: Vec<StoryKey> = finished.map(|x| x.story.key.clone()).collect();
        if keys.is_empty() {
            return Ok(material);
        }
        let ask = {
            let (jira, keys) = (jira.clone(), keys.clone());
            async move { jira.criteria(&keys).await }
        };
        let (mut found, why) = match self.read_jira_within(LOOK_LIMIT, login, ask).await {
            Ok(found) => (found, board.service.says(NOT_SHOWN)),
            Err(why) => (HashMap::new(), why.to_string()),
        };
        let unread: Vec<&StoryKey> = keys.iter().filter(|key| !found.contains_key(key)).collect();
        if !unread.is_empty() {
            material.unread.push(Unread {
                place: Some(named(&unread)),
                ..gap(Missing::Criteria, why)
            });
        }
        for candidate in &mut material.stories {
            candidate.criteria = found.remove(&candidate.story.key).unwrap_or_default();
        }
        Ok(material)
    }
}

fn old_board(service: StoryService, synced_at: Option<Timestamp>) -> String {
    let at = synced_at.map(|at| at.strftime("%Y-%m-%d %H:%M"));
    let at = at.map_or(String::new(), |at| format!(" It is from {at} UTC."));
    let service = service.name();
    format!("The last sync with {service} failed, so the board can be old.{at}")
}

fn gap(what: Missing, why: String) -> Unread {
    Unread {
        what,
        place: None,
        why,
    }
}

/// Such as `PAY-1, PAY-2 and 3 more`.
pub(in crate::engine) fn named(keys: &[&StoryKey]) -> String {
    let more = keys.len().saturating_sub(MOST_NAMED);
    let keys = keys.iter().take(MOST_NAMED);
    let keys: Vec<&str> = keys.map(|key| key.0.as_str()).collect();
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
        link: site.and_then(|site| key.page_on(site)),
    }
}

/// Stories that may be finished or not, by the reason for that.
#[derive(Default)]
struct Doubts(Vec<(&'static str, Vec<StoryKey>)>);

impl Doubts {
    fn add(&mut self, why: &'static str, key: &StoryKey) -> StoryState {
        match self.0.iter_mut().find(|(known, _)| *known == why) {
            Some((_, keys)) => keys.push(key.clone()),
            None => self.0.push((why, vec![key.clone()])),
        }
        StoryState::Unknown
    }

    fn told(self, service: StoryService) -> impl Iterator<Item = Unread> {
        self.0.into_iter().map(move |(why, keys)| {
            let why = service.says(why);
            let keys: Vec<&StoryKey> = keys.iter().collect();
            gap(Missing::Finished, format!("{why} {}.", named(&keys)))
        })
    }
}

fn in_sprint(sprint: SprintFacts, stories: Vec<SprintStory>, board: &Board) -> DemoMaterial {
    let mut doubts = Doubts::default();
    let stories = stories.into_iter().map(|story| DemoStory {
        story: line(&story.key, &story.title, board.site.as_deref()),
        kind: story.kind,
        points: story.points,
        criteria: story.criteria,
        epic: story.epic,
        prs: Vec::new(),
        by_agent: false,
        state: match story.finish {
            SprintFinish::Done => StoryState::Done,
            SprintFinish::Open => StoryState::Open,
            SprintFinish::Later => doubts.add(LATER, &story.key),
            SprintFinish::NoColumn => doubts.add(NO_COLUMN, &story.key),
            SprintFinish::Unclear => doubts.add(UNCLEAR, &story.key),
        },
    });
    let stories = stories.collect();
    DemoMaterial {
        title: sprint.name,
        goal: Some(sprint.goal).filter(|goal| !goal.trim().is_empty()),
        stories,
        unread: doubts.told(board.service).collect(),
    }
}

/// `moved` are the stories that somebody moved here in this time. The board can still have the
/// time of an earlier change for them.
fn on_board(
    shown: &Snapshot,
    period: &Period,
    moved: &HashSet<StoryKey>,
    board: &Board,
) -> Result<DemoMaterial, String> {
    if shown.columns.is_empty() {
        return Err(NO_BOARD.into());
    }
    let active = shown.sprints.iter().filter(|sprint| sprint.active);
    let active: Vec<u64> = active.map(|sprint| sprint.id).collect();
    let is_now = |sprint: Option<u64>| {
        !shown.board.has_sprints() || sprint.is_some_and(|sprint| active.contains(&sprint))
    };
    let is_pending = |story: &Story| shown.pending.contains(&story.key);
    let has_column = |story: &Story| shown.column_of(story).is_some();
    let mut stories: Vec<_> = shown
        .stories
        .iter()
        .filter(|story| story.sub_task_of.is_none() && !shown.is_in_backlog(story))
        .filter(|story| is_now(story.sprint))
        .filter(|story| {
            let is_old = story.updated.is_some_and(|at| at < period.starts());
            let is_settled = !is_pending(story) && !moved.contains(&story.key);
            let is_open = has_column(story) && !is_done(shown, story);
            is_open || !(is_old && is_settled)
        })
        .collect();
    stories.sort_by_key(|story| story.rank);
    let mut doubts = Doubts::default();
    let stories = stories.into_iter().map(|story| DemoStory {
        story: line(&story.key, &story.title, board.site.as_deref()),
        kind: story.kind.clone(),
        points: story.points,
        criteria: Vec::new(),
        epic: None,
        prs: Vec::new(),
        by_agent: false,
        state: if is_pending(story) {
            doubts.add(PENDING, &story.key)
        } else if !has_column(story) {
            doubts.add(NO_COLUMN, &story.key)
        } else if is_done(shown, story) {
            StoryState::Done
        } else {
            StoryState::Open
        },
    });
    let stories = stories.collect();
    let mut unread = vec![gap(Missing::Something, board.service.says(NO_DAY))];
    unread.extend(doubts.told(board.service));
    Ok(DemoMaterial {
        title: String::new(),
        goal: None,
        stories,
        unread,
    })
}

/// Whether the agent has a part in the story. What was dropped only counts if somebody merged
/// it. A forgotten work can have been dropped too, but it counts: it is worse to hide an agent
/// than to name one too many.
fn has_built(trace: &Trace, shown: &Snapshot, merged: &MergedPrs) -> bool {
    match trace.phase {
        Some(Phase::Queued) => false,
        Some(Phase::Dropped) => {
            let mut on_board = shown.prs.iter();
            let is_on_board = on_board.any(|pr| {
                matches!(pr.state, PrState::Merged(_)) && trace.has_opened(&pr.id, &pr.branch)
            });
            let mut merged = merged.prs.iter().map(|merged| &merged.pr);
            is_on_board || merged.any(|pr| trace.has(pr))
        }
        _ => true,
    }
}

/// Those that anybody here knows of: on the board, merged in this time, and of agents. One
/// that was closed without a merge has nothing to show. Also the repos where some can be
/// missing.
fn prs_of(
    stories: &LinkStories,
    shown: &Snapshot,
    merged: &MergedPrs,
    works: &mut Works,
    links: &Links,
) -> (HashMap<StoryKey, Vec<PrLine>>, Vec<Unread>) {
    let on_board = shown.prs.iter().map(|pr| ActivePr {
        id: pr.id.clone(),
        title: pr.title.clone(),
        branch: pr.branch.clone(),
        names: Vec::new(),
        issues: PrIssues::default(),
        commits: Vec::new(),
    });
    let mut did = GitHubActivity {
        prs: merged.prs.iter().map(|merged| merged.pr.clone()).collect(),
        ..GitHubActivity::default()
    };
    let count = did.prs.len();
    did.prs.extend(on_board);
    // An agent can have opened one when its repo still had another name.
    let names = Names::find(&did, &[], &works.traces);
    works.traces.iter_mut().for_each(|x| names.renew_trace(x));

    let is_closed = |id: &PrId| {
        let mut prs = shown.prs.iter();
        prs.any(|pr| matches!(pr.state, PrState::Closed(_)) && is_same_pr(&pr.id, id))
    };
    let on_board = shown.prs.iter();
    let on_board = on_board.filter_map(|pr| Some((pr.story.clone()?, &pr.id, Some(&pr.url))));
    let page = |id: &PrId| {
        let mut prs = merged.prs.iter();
        let found = prs.find(|merged| is_same_pr(&merged.pr.id, id));
        found.map(|merged| &merged.url)
    };
    let known = KnownPrs::new(&did.prs[..count], &works.traces, stories, links);
    let of_merged = known.unread().into_iter().filter_map(|unread| unread.place);
    let mut unlinked: BTreeSet<String> = of_merged.collect();
    let known = known.0.iter();
    let known = known.filter_map(|pr| Some((pr.story.clone()?, &pr.pr.id, page(&pr.pr.id))));
    let of_agents = works.traces.iter();
    // If somebody merged one of a dropped work, it is among the others.
    let of_agents = of_agents.filter(|trace| trace.phase != Some(Phase::Dropped));
    let of_agents = of_agents.filter_map(|trace| {
        let pr = trace.pr.as_ref()?;
        Some((trace.story.clone()?, pr, page(pr)))
    });
    let mut prs: HashMap<StoryKey, Vec<PrLine>> = HashMap::new();
    let all = on_board.chain(known).chain(of_agents);
    for (story, pr, link) in all.filter(|(_, pr, _)| !is_closed(pr)) {
        let prs = prs.entry(story).or_default();
        if !prs.iter().any(|known| is_same_pr(&known.pr, pr)) {
            prs.push(PrLine {
                pr: pr.clone(),
                link: link.cloned(),
            });
        }
    }
    // GitHub was asked again about the merged ones, and an agent knows its story anyway.
    let is_known = |id: &PrId| {
        let mut all = prs.values().flatten();
        page(id).is_some() || all.any(|line| is_same_pr(&line.pr, id))
    };
    let of_board = shown.prs.iter().filter(|pr| pr.link == Link::Unread);
    let of_board = of_board.filter(|pr| !is_closed(&pr.id) && !is_known(&pr.id));
    unlinked.extend(of_board.map(|pr| pr.id.repo.clone()));
    let unread = unlinked.into_iter().map(|repo| Unread {
        place: Some(repo),
        ..gap(Missing::PullRequests, CLOSES_UNREAD.into())
    });
    let unread = unread.collect();
    (prs, unread)
}
