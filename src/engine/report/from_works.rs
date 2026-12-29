//! What agents did by themselves. On GitHub, all of that has the name of the user.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use jiff::Timestamp;

use super::board::Board;
use super::past::Past;
use crate::domain::report::{AgentTime, Done, Item, Missing, Source, Unread, Who};
use crate::domain::work::{Merged, Phase, StepEnd, StepRecord, WorkId, Yield};
use crate::domain::{PrId, Sha, StoryKey};
use crate::ports::ActivePr;
use crate::store::{StepLine, StepPart, StepResult};

const SOME_AGENT: &str = "an agent";
const OLDER_VERSION: &str = "An older version of cruisectl has forgotten a work of an agent, so what \
    the agent did can look as if you had done it.";
const STILL_RUNS: &str = "An agent still runs, or nobody knows when it ended.";
const NO_TIME: &str = "An agent ran, but nobody knows for how long.";

/// What tells which agent it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trace {
    pub agent: String,
    /// `None` if it is one of another site in Jira.
    pub story: Option<StoryKey>,
    pub repo: String,
    pub branch: String,
    pub pr: Option<PrId>,
    /// Those that the agent made for sure. Others on its branch can be the user's.
    pub commits: HashSet<Sha>,
    /// How far the work got. `None` once it is forgotten: nobody has written that down.
    pub phase: Option<Phase>,
}

impl Trace {
    pub fn has(&self, pr: &ActivePr) -> bool {
        self.has_opened(&pr.id, &pr.branch)
    }

    /// Whether this pull request is from this work.
    pub fn has_opened(&self, pr: &PrId, branch: &str) -> bool {
        let is_same = |one: &str, other: &str| one.eq_ignore_ascii_case(other);
        let is_pr = |own: &PrId| own.number == pr.number && is_same(&own.repo, &pr.repo);
        let is_branch = self.branch == branch && is_same(&self.repo, &pr.repo);
        self.pr.as_ref().is_some_and(is_pr) || is_branch
    }
}

#[derive(Debug, Default)]
pub struct Works {
    pub traces: Vec<Trace>,
    /// The pull requests that agents have opened.
    pub items: Vec<Item>,
    pub agent_time: Vec<AgentTime>,
    pub unread: Vec<Unread>,
}

pub fn read(past: &Past, board: &Board, time: &Range<Timestamp>) -> Works {
    let mut works = Works::default();
    let is_here = |story: &StoryKey, site: Option<&String>| match (site, &board.site) {
        // A work without a story belongs to no site.
        _ if story.own_task().is_some() => true,
        (Some(there), Some(here)) => there.eq_ignore_ascii_case(here),
        (there, here) => there == here.as_ref(),
    };
    for saved in &past.works {
        let work = &saved.work;
        let account = saved.beside.account.as_ref();
        let trace = Trace {
            agent: saved
                .beside
                .agent
                .clone()
                .unwrap_or_else(|| SOME_AGENT.into()),
            story: is_here(&work.story, account.map(|x| &x.site)).then(|| work.story.clone()),
            repo: work.repo.clone(),
            branch: work.branch.clone(),
            pr: work.pr.clone(),
            commits: HashSet::new(),
            phase: Some(work.phase),
        };
        works.add(trace, steps(past, work.id), time);
    }
    for (farewell, site) in &past.farewells {
        let trace = Trace {
            agent: farewell.agent.clone(),
            story: is_here(&farewell.story, site.as_ref()).then(|| farewell.story.clone()),
            repo: farewell.repo.clone(),
            branch: farewell.branch.clone(),
            pr: farewell.pr.clone(),
            commits: HashSet::new(),
            phase: None,
        };
        works.add(trace, steps(past, farewell.work), time);
    }
    for work in &past.lost {
        let steps = steps(past, *work);
        if steps.iter().any(|line| time.contains(&moment(line))) {
            works.lacks(Missing::WhoDidIt, None, OLDER_VERSION);
            works.lacks(Missing::RunningTime, None, OLDER_VERSION);
        }
        // Its commits are still known.
        let trace = Trace {
            agent: SOME_AGENT.into(),
            ..Trace::default()
        };
        works.add(trace, steps, time);
    }
    works
}

fn steps(past: &Past, work: WorkId) -> &[StepLine] {
    past.steps.get(&work).map_or(&[], Vec::as_slice)
}

fn moment(line: &StepLine) -> Timestamp {
    match &line.part {
        StepPart::Began(record) => record.began,
        StepPart::Ended { at, .. } => *at,
    }
}

impl Works {
    fn add(&mut self, mut trace: Trace, steps: &[StepLine], time: &Range<Timestamp>) {
        let mut open: HashMap<_, &StepRecord> = HashMap::new();
        for line in steps {
            let (result, spent, at) = match &line.part {
                StepPart::Began(record) => {
                    open.insert(line.step, record);
                    continue;
                }
                StepPart::Ended { result, spent, at } => (result, spent, *at),
            };
            match result {
                StepResult::Said(StepEnd::Done(given)) | StepResult::Seen(given) => match given {
                    Yield::Commit(Some(commit))
                    | Yield::CommitWithout { commit, .. }
                    | Yield::MergedMain(Merged::Done { commit, .. }) => {
                        trace.commits.insert(commit.clone());
                    }
                    Yield::Opened(pr) if time.contains(&at) => {
                        self.items.push(opened(pr, &trace, at));
                    }
                    _ => {}
                },
                _ => {}
            }
            let began = open.remove(&line.step).filter(|x| is_run(x, time));
            if let Some((record, story)) = began.zip(trace.story.as_ref()) {
                match spent {
                    // No agent takes no time, so none ran.
                    Some(spent) if spent.seconds == 0 => {}
                    Some(spent) => self.agent_time.push(AgentTime {
                        story: story.clone(),
                        agent: trace.agent.clone(),
                        at: record.began,
                        seconds: spent.seconds,
                    }),
                    None => self.lacks(Missing::RunningTime, Some(story), NO_TIME),
                }
            }
        }
        if let Some(story) = &trace.story
            && open.values().any(|record| is_run(record, time))
        {
            self.lacks(Missing::RunningTime, Some(story), STILL_RUNS);
        }
        self.traces.push(trace);
    }

    fn lacks(&mut self, what: Missing, story: Option<&StoryKey>, why: &str) {
        let place = story.map(ToString::to_string);
        let why = why.into();
        self.unread.push(Unread { what, place, why });
    }
}

/// Whether an agent ran in this step and began in this time.
fn is_run(record: &StepRecord, time: &Range<Timestamp>) -> bool {
    record.step.needs_agent() && record.attempt > 0 && time.contains(&record.began)
}

fn opened(pr: &PrId, trace: &Trace, at: Timestamp) -> Item {
    Item {
        at: Some(at),
        who: Who::Agent(trace.agent.clone()),
        story: trace.story.clone(),
        done: Done::Opened {
            pr: pr.clone(),
            title: String::new(),
        },
        link: None,
        source: Source::Log,
    }
}
