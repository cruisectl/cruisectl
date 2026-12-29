//! What the user and their agents did in some days.
//!
//! Jira and GitHub tell everything that was done with the logins of the user, also outside of
//! cruisectl. Only this computer knows what of it agents did, and what was undone. So each
//! gives its part, and [`Report::new`] puts the same things together.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use tokio::task::JoinSet;

use self::board::Board;
use self::from_log::{Live, Logged};
use self::from_works::{Trace, Works};
use self::past::Past;
use self::same_repo::{Names, pr_of};
use super::Engine;
use super::details::LOGIN_CHANGED;
use super::linking::{LinkStories, Links};
use super::text::one_line;
use crate::domain::report::{
    Done, Facts, Item, MOST_DAYS, Missing, Period, PrNames, Report, ReportOf, Unread, Who, Zone,
};
use crate::domain::{Link, PrId, SprintFacts, SprintState, StoryKey, StoryService};
use crate::ports::{ActivePr, GitHubActivity, Jira, LOOK_LIMIT, PortError};

mod board;
mod from_log;
mod from_works;
mod past;
mod same_repo;
pub(in crate::engine) mod slides;
#[cfg(test)]
pub mod tests;

const NOT_STARTED: &str = "This sprint hasn't started yet, so there is nothing to tell about it.";
const NO_END: &str = "Jira doesn't say when this sprint ended. Choose the days instead.";
const MAYBE_TWICE: &str = "Nobody could look up whether these stories have another key now. If so, \
    what was done is there twice.";
const CLOSES_UNREAD: &str = "GitHub didn't tell which issues some pull requests close, so what was \
                             done there has no story.";
/// Each is a question to Jira.
pub(super) const MOST_KEYS: usize = 5;
const KEY_LIMIT: Duration = Duration::from_secs(8);

impl Engine {
    /// Nothing of it is kept. The error is for the user.
    pub(super) async fn report_of(&self, of: ReportOf) -> Result<Report, String> {
        let (jira, login, _) = self.jira_of_now();
        let github_login = *self.github_logins().borrow();
        let is_same_login = || {
            let is_same = *self.logins().borrow() == login;
            is_same && *self.github_logins().borrow() == github_login
        };
        let (period, is_cut) = self.period_of(of, &jira, login).await?;
        let time = period.to_read();
        let ask_jira = {
            let (jira, time) = (jira.clone(), time.clone());
            async move { jira.activity(time).await }
        };
        let ask_github = {
            let (github, time) = (self.ports().github.clone(), time.clone());
            async move { github.activity(time).await }
        };
        let (in_jira, on_github, past) = tokio::join!(
            self.read_jira_within(LOOK_LIMIT, login, ask_jira),
            self.ask_github_for_user(github_login, ask_github),
            self.past(time.start),
        );
        // The rest would be about somebody else.
        if !is_same_login() {
            return Err(LOGIN_CHANGED.into());
        }
        let in_jira = in_jira.map_err(|why| why.to_string());
        // What is here is far too little to look like a report.
        if let (Err(jira), Err(github)) = (&in_jira, &on_github) {
            let is_same = jira == github;
            return Err(if is_same {
                jira.clone()
            } else {
                format!("{jira} {github}")
            });
        }
        let board = Board::of(&self.lock());
        let (past, past_problem) = match past {
            Ok(past) => (past, None),
            Err(why) => (Past::default(), Some(why)),
        };
        let mut parts = Parts {
            logged: from_log::read(&past.log, &board, &time),
            works: from_works::read(&past, &board, &time),
            unread: unread_past(&past, past_problem.as_ref()),
            in_jira,
            on_github,
            board,
            site: self.ports().github.site(),
        };
        let (keys, unknown) = self.keys_of_now(&jira, login, parts.unknown_keys()).await;
        let state = self.lock();
        if !is_same_login() {
            return Err(LOGIN_CHANGED.into());
        }
        parts.renew_keys(&keys);
        if !unknown.is_empty() {
            let unknown: Vec<String> = unknown.iter().map(ToString::to_string).collect();
            parts.unread.push(Unread {
                what: Missing::Moves,
                place: Some(unknown.join(", ")),
                why: MAYBE_TWICE.into(),
            });
        }
        if is_cut {
            parts.unread.insert(
                0,
                Unread {
                    what: Missing::Something,
                    place: None,
                    why: format!(
                        "The sprint is longer than a report can be, so only its last {MOST_DAYS} \
                     days are here."
                    ),
                },
            );
        }
        Ok(Report::new(period, parts.facts(&state.links)))
    }

    /// Whether it lacks the first days of its sprint too.
    async fn period_of(
        &self,
        of: ReportOf,
        jira: &Arc<dyn Jira>,
        login: u64,
    ) -> Result<(Period, bool), String> {
        let (id, zone) = match of {
            ReportOf::Days(period) => return Ok((period, false)),
            ReportOf::Sprint(id, zone) => (id, here(&zone)),
        };
        self.sprint_of(id, &zone, jira, login).await.map(|x| x.1)
    }

    /// The sprint, its days, and whether they lack its first ones.
    async fn sprint_of(
        &self,
        id: u64,
        zone: &TimeZone,
        jira: &Arc<dyn Jira>,
        login: u64,
    ) -> Result<(SprintFacts, (Period, bool)), String> {
        let jira = jira.clone();
        let sprint = self.read_jira(login, async move { jira.sprint(id).await });
        let sprint = sprint.await.map_err(|why| why.to_string())?;
        let now = Timestamp::now();
        let starts = sprint.starts.filter(|starts| *starts < now);
        let ends = match sprint.state {
            SprintState::Future => return Err(NOT_STARTED.into()),
            SprintState::Active => now,
            // Jira doesn't have the day for every old one.
            SprintState::Closed => sprint.closed.or(sprint.ends).ok_or(NO_END)?.min(now),
        };
        let period = Period::end_of(starts.ok_or(NOT_STARTED)?, ends, zone);
        Ok((sprint, period.map_err(|why| why.to_string())?))
    }

    /// The keys that these stories have now, and the stories of which nobody knows. A story
    /// that moved to another project gets a new one.
    pub(super) async fn keys_of_now(
        &self,
        jira: &Arc<dyn Jira>,
        login: u64,
        old: BTreeSet<StoryKey>,
    ) -> (BTreeMap<StoryKey, StoryKey>, BTreeSet<StoryKey>) {
        let mut asking = JoinSet::new();
        let mut unknown = BTreeSet::new();
        for (count, old) in old.into_iter().enumerate() {
            if count >= MOST_KEYS {
                unknown.insert(old);
                continue;
            }
            let (engine, jira) = (self.clone(), jira.clone());
            asking.spawn(async move {
                let key = old.clone();
                let ask = async move { jira.details(&key, None).await };
                let story = engine.read_jira_within(KEY_LIMIT, login, ask).await;
                (old, story)
            });
        }
        let mut keys = BTreeMap::new();
        for (old, story) in asking.join_all().await {
            match story {
                Ok(story) => {
                    keys.insert(old, story.key);
                }
                // One that is gone keeps the name that the user knows.
                Err(PortError::Refused(_)) => {}
                Err(_) => {
                    unknown.insert(old);
                }
            }
        }
        (keys, unknown)
    }
}

/// If it isn't known here, the pages say that the days don't fit.
fn here(zone: &Zone) -> TimeZone {
    zone.find().unwrap_or_else(TimeZone::system)
}

fn unread_past(past: &Past, problem: Option<&String>) -> Vec<Unread> {
    let of = |what: Missing, problems: &[String]| {
        let all = problems.iter().chain(problem);
        let all = all.map(|why| Unread {
            what,
            place: None,
            why: why.clone(),
        });
        all.collect::<Vec<_>>()
    };
    [
        of(Missing::Something, &past.log_problems),
        of(Missing::WhoDidIt, &past.work_problems),
        of(Missing::RunningTime, &past.work_problems),
    ]
    .concat()
}

/// What each place knows, before it is put together.
struct Parts {
    in_jira: Result<Facts, String>,
    on_github: Result<GitHubActivity, String>,
    logged: Logged,
    works: Works,
    unread: Vec<Unread>,
    board: Board,
    /// Where the pages of GitHub are.
    site: Option<String>,
}

impl Parts {
    /// Stories of our log that neither Jira nor the board has under this key. A work without a
    /// story has a key that Jira can't know.
    fn unknown_keys(&self) -> BTreeSet<StoryKey> {
        let Ok(in_jira) = &self.in_jira else {
            return BTreeSet::new();
        };
        let known = in_jira.stories.iter().chain(&self.board.stories);
        let known: HashSet<&StoryKey> = known.map(|story| &story.key).collect();
        let items = self.logged.items.iter().chain(&self.logged.undone);
        let items = items.filter_map(|item| item.story.as_ref());
        let times = self.works.agent_time.iter().map(|time| &time.story);
        let all = items.chain(times).filter(|key| key.own_task().is_none());
        let all = all.filter(|key| !known.contains(key));
        all.cloned().collect()
    }

    fn renew_keys(&mut self, keys: &BTreeMap<StoryKey, StoryKey>) {
        let renew = |key: &mut StoryKey| {
            if let Some(now) = keys.get(key) {
                key.clone_from(now);
            }
        };
        let Logged {
            items,
            undone,
            live,
            ..
        } = &mut self.logged;
        let items = items.iter_mut().chain(undone).chain(&mut self.works.items);
        items.filter_map(|item| item.story.as_mut()).for_each(renew);
        for live in live {
            renew(&mut live.story);
        }
        let times = self.works.agent_time.iter_mut();
        times.for_each(|time| renew(&mut time.story));
        let traces = self.works.traces.iter_mut();
        traces.filter_map(|x| x.story.as_mut()).for_each(renew);
    }

    fn facts(self, links: &Links) -> Vec<Facts> {
        let Self {
            in_jira,
            on_github,
            logged,
            mut works,
            mut unread,
            board,
            site,
        } = self;
        let has_gap = |unread: &[Unread]| !unread.is_empty();
        // GitHub has answers in issues and in pull requests.
        let place = match board.service {
            StoryService::Jira => "Jira",
            StoryService::GitHub => "issues",
        };
        let in_jira = in_jira.unwrap_or_else(|why| not_read(place, &why, &OF_JIRA));
        if has_gap(&in_jira.unread) {
            unread.extend(logged.unsure_in_jira);
        }
        let mut on_github = on_github.unwrap_or_else(|why| GitHubActivity {
            facts: not_read("GitHub", &why, &OF_GITHUB),
            prs: Vec::new(),
        });
        if has_gap(&on_github.facts.unread) {
            unread.extend(logged.unsure_on_github);
        }
        unread.extend(logged.unread);
        unread.append(&mut works.unread);

        let mut ours = logged.items;
        ours.append(&mut works.items);
        let names = Names::find(&on_github, &ours, &works.traces);
        for item in &mut ours {
            names.renew_item(item);
        }
        works.traces.iter_mut().for_each(|x| names.renew_trace(x));
        for item in &mut ours {
            name_environments(&mut item.done, &on_github.facts.items);
        }

        let stories = board.stories.iter().chain(&in_jira.stories);
        let stories = stories.map(|story| story.key.clone());
        let of_works = works.traces.iter().filter_map(|x| x.story.clone());
        let stories = LinkStories::of(board.service, stories.chain(of_works));
        let prs = KnownPrs::new(&on_github.prs, &works.traces, &stories, links);
        unread.extend(prs.unread());
        for item in &mut on_github.facts.items {
            prs.complete(item);
            prs.say_who(item, &works.traces, &logged.live);
        }
        for item in &mut ours {
            item.link = item
                .link
                .take()
                .or_else(|| page_of(&item.done, site.as_ref()?));
            prs.complete(item);
            if let Some((title, story)) = pr_of(&item.done).and_then(|pr| board.prs.get(pr)) {
                set_title(&mut item.done, title);
                item.story = item.story.take().or_else(|| story.clone());
            }
        }

        let items = ours.iter().chain(&on_github.facts.items);
        let named = items.filter_map(|item| item.story.as_ref());
        let named = named.chain(works.agent_time.iter().map(|time| &time.story));
        let named: HashSet<&StoryKey> = named.collect();
        let ours = Facts {
            stories: board
                .stories
                .iter()
                .filter(|story| named.contains(&story.key))
                .cloned()
                .collect(),
            items: ours,
            undone: logged.undone,
            hours: Vec::new(),
            agent_time: works.agent_time,
            unread,
            names: prs.names(links, board.service),
        };
        vec![in_jira, on_github.facts, ours]
    }
}

/// What a report lacks without a service.
const OF_JIRA: [Missing; 3] = [Missing::Moves, Missing::Answers, Missing::Hours];
const OF_GITHUB: [Missing; 5] = [
    Missing::Commits,
    Missing::PullRequests,
    Missing::Reviews,
    Missing::Answers,
    Missing::Deployments,
];

fn not_read(service: &str, why: &str, lacks: &[Missing]) -> Facts {
    let unread = lacks.iter().map(|what| Unread {
        what: *what,
        // The other service has answers too.
        place: (*what == Missing::Answers).then(|| service.into()),
        why: why.into(),
    });
    Facts {
        unread: unread.collect(),
        ..Facts::default()
    }
}

/// The pull requests of the time, each with its story and with the agent on its branch.
struct KnownPrs<'a>(Vec<KnownPr<'a>>);

struct KnownPr<'a> {
    pr: &'a ActivePr,
    story: Option<StoryKey>,
    /// Whether it can have a story that nobody knows.
    is_unread: bool,
    trace: Option<&'a Trace>,
}

impl<'a> KnownPrs<'a> {
    fn new(prs: &'a [ActivePr], traces: &'a [Trace], stories: &LinkStories, links: &Links) -> Self {
        let known = prs.iter().map(|pr| {
            let trace = traces.iter().find(|trace| trace.has(pr));
            let (link, story) = links.story_of(pr, stories);
            let story = match (link, story) {
                (Link::Manual, story) => story,
                // Whoever has handed a story over knows better than a title.
                (_, story) => trace.and_then(|trace| trace.story.clone()).or(story),
            };
            KnownPr {
                pr,
                is_unread: link == Link::Unread && story.is_none(),
                story,
                trace,
            }
        });
        Self(known.collect())
    }

    /// The repos of which GitHub didn't tell what gets closed.
    fn unread(&self) -> Vec<Unread> {
        let repos = self.0.iter().filter(|known| known.is_unread);
        let repos: BTreeSet<&str> = repos.map(|known| known.pr.id.repo.as_str()).collect();
        let unread = repos.into_iter().map(|repo| Unread {
            what: Missing::Stories,
            place: Some(repo.into()),
            why: CLOSES_UNREAD.into(),
        });
        unread.collect()
    }

    /// What each of them names, also if nobody knows such a story.
    fn names(&self, links: &Links, service: StoryService) -> Vec<PrNames> {
        let names = self
            .0
            .iter()
            .map(|known| links.names_of(known.pr, known.story.as_ref(), service));
        names.collect()
    }

    /// The one that this is about, or that it came with.
    fn of(&self, done: &Done) -> Option<&KnownPr<'a>> {
        let is_it = |known: &&KnownPr<'_>| match done {
            Done::Committed { sha, .. } => known.pr.commits.contains(sha),
            done => pr_of(done).is_some_and(|pr| is_same_pr(pr, &known.pr.id)),
        };
        let mut found = self.0.iter().filter(is_it);
        let first = found.next()?;
        // A commit can come with several.
        let with_story = std::iter::once(first)
            .chain(found)
            .find(|x| x.story.is_some());
        Some(with_story.unwrap_or(first))
    }

    fn complete(&self, item: &mut Item) {
        if let Some(known) = self.of(&item.done) {
            set_title(&mut item.done, &known.pr.title);
            item.story = item.story.take().or_else(|| known.story.clone());
        }
    }

    /// Commits have the name of the user, whoever made them.
    fn say_who(&self, item: &mut Item, traces: &[Trace], live: &[Live]) {
        let Done::Committed { sha, .. } = &item.done else {
            return;
        };
        if let Some(trace) = traces.iter().find(|trace| trace.commits.contains(sha)) {
            item.who = Who::Agent(trace.agent.clone());
            item.story = item.story.take().or_else(|| trace.story.clone());
            return;
        }
        let on_branch = self.of(&item.done).and_then(|known| known.trace);
        let beside = || {
            let (at, story) = item.at.zip(item.story.as_ref())?;
            let is_it = |live: &&Live| {
                let has_ended = live.until.is_some_and(|until| until <= at);
                live.story == *story && live.from <= at && !has_ended
            };
            live.iter().find(is_it).map(|live| &live.agent)
        };
        let agent = on_branch.map(|trace| &trace.agent).or_else(beside);
        if let Some(agent) = agent {
            item.who = Who::With(agent.clone());
        }
    }
}

/// Where GitHub shows this. Our log keeps no links.
fn page_of(done: &Done, site: &str) -> Option<String> {
    if let Done::Deployed { repo, run, .. } = done {
        return Some(format!("{site}/{repo}/actions/runs/{run}"));
    }
    let pr = pr_of(done)?;
    Some(format!("{site}/{}/pull/{}", pr.repo, pr.number))
}

fn is_same_pr(one: &PrId, other: &PrId) -> bool {
    one.number == other.number && one.repo.eq_ignore_ascii_case(&other.repo)
}

/// What is from here has none.
fn set_title(done: &mut Done, known: &str) {
    if let Done::Opened { title, .. } | Done::Merged { title, .. } | Done::Reviewed { title, .. } =
        done
        && title.is_empty()
    {
        *title = known.into();
    }
}

/// Our log has the names of the environments in one text. Any of them can have a comma
/// itself, so only the names that GitHub gives tell where one ends.
fn name_environments(ours: &mut Done, on_github: &[Item]) {
    let Done::Deployed {
        run, environments, ..
    } = ours
    else {
        return;
    };
    let text = environments.join(", ");
    let is_all = |names: &[String]| {
        let names: Vec<String> = names.iter().map(|name| one_line(name)).collect();
        // In whatever order.
        text.len() == names.join(", ").len() && names.iter().all(|name| text.contains(name))
    };
    let known = on_github.iter().find_map(|item| match &item.done {
        Done::Deployed {
            run: other,
            environments,
            ..
        } if other == run && is_all(environments) => Some(environments.clone()),
        _ => None,
    });
    *environments = known.unwrap_or_else(|| text.split(", ").map(Into::into).collect());
}
