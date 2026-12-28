//! Why a story or a pull request doesn't move on.
//!
//! Every reason is a fact from Jira, from GitHub or from the engine. What an AI thinks about it
//! is none, and neither is what an agent says: only that it asks, gave up or failed. What
//! couldn't be read stands beside the reasons, so that nobody takes it for fine.

use jiff::Timestamp;
use uuid::Uuid;

use super::numbers::StopKind;
use super::work::{Waiting, WorkId, WorkView};
use super::{
    Gap, How, MergeBlock, Need, Pause, Pr, PrId, PrState, Readiness, RemarkId, Right, RunIndex,
    RunState, Session, Snapshot, Story, StoryKey, Wants, is_done, is_unstarted,
};

mod agents;
mod checks;
mod order;
mod prs;
mod text;

#[cfg(test)]
mod tests;

/// Nothing holds it up if all of them are empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhyStuck {
    /// The most important one is first: what the user can do something about, then what others
    /// have to do, then what an agent is at, and last what passes by itself.
    pub reasons: Vec<StuckReason>,
    /// There can be more reasons in what this names.
    pub unread: Vec<StuckUnread>,
    /// What an AI found is no reason, but nobody should call such a story free.
    pub doubt: Option<StuckDoubt>,
}

/// What the check of a story found that nobody has started yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StuckDoubt {
    Unclear,
    TooBig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StuckReason {
    pub why: StuckBy,
    pub turn: StuckTurn,
    /// `None` if nobody knows. Of a check it is the start, because GitHub doesn't tell when it
    /// failed.
    pub since: Option<Timestamp>,
    /// The pull request that it is about.
    pub pr: Option<PrId>,
    /// Where its cause is to be seen.
    pub opens: StuckPlace,
}

/// Its names come from outside. The words in `text.rs` are safe to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StuckBy {
    Agent {
        /// `None` if nobody knows which one it is.
        name: Option<String>,
        stands: StuckAgent,
    },
    Check {
        name: String,
        workflow: Option<String>,
        /// `None` if it hasn't started.
        state: Option<RunState>,
        need: Need,
        /// The environments whose deployment waits for a yes in its run.
        waits_for: Vec<String>,
    },
    /// This reviewer wants changes.
    ChangesWanted(String),
    /// The review that this person or team was asked for is missing.
    ReviewOf(String),
    /// The same for an AI.
    AiReviewOf(String),
    /// Comments of this person that wait for an answer.
    Comments {
        by: String,
        count: usize,
    },
    AiComments(usize),
    /// So many open threads that nobody has read here.
    UnreadThreads(u32),
    /// So many checks that an agent weakened, and nobody has said why that is fine.
    Weakened(usize),
    /// Anything else that stops a merge.
    Merge(MergeBlock),
    ClosedUnmerged,
    /// The user may not move the stories of this project in Jira.
    NoMoveRight(String),
}

impl StuckReason {
    /// What it is about, which stays the same while its state changes.
    pub fn topic(&self) -> String {
        let what = match &self.why {
            StuckBy::Agent { name, .. } => format!("agent {name:?}"),
            StuckBy::Check { name, .. } => format!("check {name:?}"),
            StuckBy::Comments { by, .. } => format!("comments {by:?}"),
            StuckBy::AiComments(_) => "comments of an AI".into(),
            StuckBy::UnreadThreads(_) | StuckBy::Merge(MergeBlock::OpenThreads(_)) => {
                "threads".into()
            }
            StuckBy::Weakened(_) => "weakened checks".into(),
            other => format!("{other:?}"),
        };
        format!("{what} {:?}", self.pr)
    }
}

/// How an agent stands that doesn't get on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StuckAgent {
    Asks(Wants),
    UsageLimit {
        /// Whether it goes on by itself afterwards.
        goes_on: bool,
    },
    Failed,
    Stalled,
    Finished,
    Ended(How),
    /// One that works by itself stands still until the user acts.
    Stopped(StopKind),
    /// Why it does nothing although it could, in the words of the engine.
    Trouble(String),
    /// Its work can go to the team.
    IsClean,
    /// So many others begin before it, if that is known.
    WaitsToBegin(Option<usize>),
    WaitsForGitHub,
    Waits(Waiting),
}

/// Who can end it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StuckTurn {
    You,
    Person(String),
    /// Somebody of a team, or whoever has the right to it.
    Somebody,
    /// An agent is at it.
    Agent(Option<String>),
    /// It passes by itself.
    Nobody,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StuckPlace {
    Story,
    Session(Uuid),
    Work(WorkId),
    /// The pull request as a whole.
    Pr,
    Checks,
    Run {
        run: u64,
        job: Option<u64>,
    },
    /// What was said about the pull request, at this remark if it is known.
    Talk(Option<RemarkId>),
    /// A page of another service or of GitHub. Check it before you open it.
    Web(String),
}

/// What nobody could read, so that a reason can be missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StuckUnread {
    /// The story isn't among those that were read.
    Story,
    /// This pull request isn't among those that were read.
    Pr(PrId),
    /// Not all pull requests are known, so there can be one.
    PrsOfStory,
    /// Something about a pull request.
    OfPr(PrId, Gap),
    /// What agents do by themselves.
    Works,
    /// Nobody asks this service right now, so its data is old.
    Paused(Pause),
    /// Something doesn't work, such as the network. It can be about something else.
    Trouble,
    /// The snapshot was too long, and a part is left out.
    Cut,
    /// GitHub isn't set up. With the advice about that, if there is one.
    NoGitHub(String),
    /// Nothing new comes from the engine.
    Engine,
}

impl WhyStuck {
    pub fn of_story(key: &StoryKey, s: &Snapshot) -> Self {
        let works: Vec<_> = open_works(s).filter(|work| work.story == *key).collect();
        let is_its = |pr: &&Pr| {
            let mut of_works = works.iter().filter_map(|work| work.pr.as_ref());
            pr.story.as_ref() == Some(key) || of_works.any(|id| *id == pr.id)
        };
        let prs: Vec<_> = s.prs.iter().filter(is_its).collect();
        let story = s.stories.iter().find(|story| story.key == *key);
        let mut unread = Vec::new();
        unread.extend(story.is_none().then_some(StuckUnread::Story));
        unread.extend((!knows_all_prs(s)).then_some(StuckUnread::PrsOfStory));

        let is_over = story.is_some_and(|story| is_done(s, story));
        let is_mine = |person| s.is_me(person);
        let moves = story.filter(|story| story.assignee.as_ref().is_some_and(is_mine));
        let moves = moves.filter(|_| !is_over);
        let denied = moves.and_then(|story| s.denies(Right::Move, &story.key));
        let denied = denied.map(|project| StuckReason {
            why: StuckBy::NoMoveRight(project.into()),
            turn: StuckTurn::Somebody,
            since: None,
            pr: None,
            opens: StuckPlace::Story,
        });
        let about = About {
            story: Some(key),
            session: newest_session(s, key, None).filter(|_| !is_over),
            needs_no_other: is_over,
            prs,
            works,
            ..About::nothing(s)
        };
        WhyStuck {
            doubt: story.and_then(|story| about.doubt(story)),
            ..about.why(denied, unread)
        }
    }

    pub fn of_pr(id: &PrId, s: &Snapshot) -> Self {
        let Some(pr) = s.prs.iter().find(|pr| pr.id == *id) else {
            let unread = vec![StuckUnread::Pr(id.clone())];
            return About::nothing(s).why(None, unread);
        };
        let key = pr.story.as_ref();
        let mut stories = s.stories.iter();
        let is_over = stories.any(|story| Some(&story.key) == key && is_done(s, story));
        let session = key.filter(|_| pr.is_open() && !is_over);
        let about = About {
            story: key,
            session: session.and_then(|key| newest_session(s, key, Some(&id.repo))),
            prs: vec![pr],
            works: open_works(s).filter(|work| is_work_of(work, pr)).collect(),
            ..About::nothing(s)
        };
        about.why(None, Vec::new())
    }

    /// Whether everything was read and nothing speaks against going on.
    pub fn is_free(&self) -> bool {
        self.reasons.is_empty() && self.unread.is_empty() && self.doubt.is_none()
    }
}

/// What the question is about, with all that belongs to it.
struct About<'a> {
    snapshot: &'a Snapshot,
    runs: RunIndex<'a>,
    story: Option<&'a StoryKey>,
    prs: Vec<&'a Pr>,
    works: Vec<&'a WorkView>,
    /// The only session whose state counts. `None` also once nobody waits for it any more.
    session: Option<&'a Session>,
    /// Whether a pull request that was closed without a merge needs no other one.
    needs_no_other: bool,
}

impl<'a> About<'a> {
    fn nothing(snapshot: &'a Snapshot) -> Self {
        Self {
            snapshot,
            runs: RunIndex::new(snapshot),
            story: None,
            prs: Vec::new(),
            works: Vec::new(),
            session: None,
            needs_no_other: false,
        }
    }

    fn why(&self, first: Option<StuckReason>, mut unread: Vec<StuckUnread>) -> WhyStuck {
        let s = self.snapshot;
        let mut reasons: Vec<_> = first.into_iter().chain(self.of_agents()).collect();
        for pr in self.prs.iter().filter(|pr| pr.is_open()) {
            reasons.extend(self.of_pr(pr));
            unread.extend(self.unread_of(pr));
        }
        reasons.extend(self.closed());
        order::sort(&mut reasons);
        // A demo has no such agents.
        let lacks_works = s.works.is_none() && !s.demo;
        unread.extend(lacks_works.then_some(StuckUnread::Works));
        unread.extend(s.pauses.iter().cloned().map(StuckUnread::Paused));
        unread.extend((!s.problems.is_empty()).then_some(StuckUnread::Trouble));
        unread.extend(s.is_cut.then_some(StuckUnread::Cut));
        WhyStuck {
            reasons,
            unread,
            doubt: None,
        }
    }

    fn doubt(&self, story: &Story) -> Option<StuckDoubt> {
        if !self.prs.is_empty() || !is_unstarted(self.snapshot, story) {
            return None;
        }
        match story.readiness {
            Readiness::Unclear(_) => Some(StuckDoubt::Unclear),
            Readiness::TooBig(_) => Some(StuckDoubt::TooBig),
            Readiness::Unknown | Readiness::Ready => None,
        }
    }

    /// One that was closed says nothing once there is another one, or if the story is done
    /// without it.
    fn closed(&self) -> Option<StuckReason> {
        let is_closed = |pr: &&Pr| matches!(pr.state, PrState::Closed(_));
        let newest = self.prs.iter().max_by_key(|pr| pr.state.ended())?;
        let is_all = !self.needs_no_other && self.prs.iter().all(is_closed);
        is_all.then(|| StuckReason {
            why: StuckBy::ClosedUnmerged,
            turn: self.turn_of_author(newest),
            since: newest.state.ended(),
            pr: Some(newest.id.clone()),
            opens: StuckPlace::Pr,
        })
    }

    /// Whose turn it is to change the pull request.
    fn turn_of_author(&self, pr: &Pr) -> StuckTurn {
        if !self.snapshot.is_me(&pr.author) {
            return StuckTurn::Person(pr.author.name.clone());
        }
        self.turn_of_agent(pr).unwrap_or(StuckTurn::You)
    }

    /// If an agent gets on with this pull request right now.
    /// One that works in another repo never touches it.
    fn turn_of_agent(&self, pr: &Pr) -> Option<StuckTurn> {
        let s = self.snapshot;
        let session = self
            .story
            .and_then(|key| newest_session(s, key, Some(&pr.id.repo)));
        let session = session.filter(|session| session.state.is_under_way());
        let mut works = self.works.iter().filter(|work| is_work_of(work, pr));
        let work = works.find(|work| work.is_under_way());
        let of_session = session.map(|session| Some(session.agent.clone()));
        let name = of_session.or_else(|| work.map(|work| work.agent.clone()));
        name.map(StuckTurn::Agent)
    }
}

/// Those of the site that is shown and that aren't over.
fn open_works(s: &Snapshot) -> impl Iterator<Item = &WorkView> {
    let works = s.works.iter().flatten();
    works.filter(|work| !work.phase.is_over() && s.is_same_site(work.account.as_ref()))
}

/// Before it has a pull request, only the story and the repo tell where it belongs.
fn is_work_of(work: &WorkView, pr: &Pr) -> bool {
    let is_there = || {
        let is_same_repo = work.repo.eq_ignore_ascii_case(&pr.id.repo);
        is_same_repo && pr.story.as_ref() == Some(&work.story)
    };
    work.pr.as_ref().map_or_else(is_there, |id| *id == pr.id)
}

/// The one whose state is the most recent, of all repos or of this one. Of two with the same
/// time the later one in the snapshot wins, as in My work.
fn newest_session<'a>(s: &'a Snapshot, key: &StoryKey, repo: Option<&str>) -> Option<&'a Session> {
    let is_in = |session: &Session| repo.is_none_or(|x| session.repo.eq_ignore_ascii_case(x));
    let all = s.sessions.iter().filter(|session| s.is_of_site(session));
    let its = all.filter(|session| session.story == *key && is_in(session));
    its.max_by_key(|session| session.since)
}

/// Without a repo, only the login tells an answer of GitHub from none.
fn knows_all_prs(s: &Snapshot) -> bool {
    let has_answered = !s.repos.is_empty() || s.github_me.is_some();
    has_answered && s.repos.iter().all(|repo| repo.knows_prs)
}
