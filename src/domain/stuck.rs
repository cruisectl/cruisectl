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
    Gap, How, MergeBlock, Need, Pause, Pr, PrId, PrState, RemarkId, Right, RunIndex, RunState,
    Session, Snapshot, StoryKey, Wants, is_done, newest_sessions,
};

mod agents;
mod checks;
mod order;
mod prs;
mod text;

#[cfg(test)]
mod tests;

/// Nothing holds it up if both are empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhyStuck {
    /// The most important one is first: what the user can do something about, then what others
    /// have to do, then what an agent is at, and last what passes by itself.
    pub reasons: Vec<StuckReason>,
    /// There can be more reasons in what this names.
    pub unread: Vec<StuckUnread>,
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
    /// Anything else that stops a merge.
    Merge(MergeBlock),
    ClosedUnmerged,
    /// The user may not move the stories of this project in Jira.
    NoMoveRight(String),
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
    /// The snapshot was too long, and a part is left out.
    Cut,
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

        let is_mine = |person| s.is_me(person);
        let moves = story
            .filter(|story| story.assignee.as_ref().is_some_and(is_mine) && !is_done(s, story));
        let denied = moves.and_then(|story| s.denies(Right::Move, &story.key));
        let denied = denied.map(|project| StuckReason {
            why: StuckBy::NoMoveRight(project.into()),
            turn: StuckTurn::Somebody,
            since: None,
            pr: None,
            opens: StuckPlace::Story,
        });
        let mut about = About::new(s, Some(key), prs, works);
        about.is_done = story.is_some_and(|story| is_done(s, story));
        about.why(denied, unread)
    }

    pub fn of_pr(id: &PrId, s: &Snapshot) -> Self {
        let Some(pr) = s.prs.iter().find(|pr| pr.id == *id) else {
            let unread = vec![StuckUnread::Pr(id.clone())];
            return About::new(s, None, Vec::new(), Vec::new()).why(None, unread);
        };
        let key = pr.story.as_ref();
        let is_its = |work: &&WorkView| work.pr.as_ref() == Some(id) || Some(&work.story) == key;
        let works = open_works(s).filter(is_its).collect();
        About::new(s, key, vec![pr], works).why(None, Vec::new())
    }

    /// Whether everything was read and nothing speaks against going on.
    pub fn is_free(&self) -> bool {
        self.reasons.is_empty() && self.unread.is_empty()
    }
}

/// What the question is about, with all that belongs to it.
struct About<'a> {
    snapshot: &'a Snapshot,
    runs: RunIndex<'a>,
    prs: Vec<&'a Pr>,
    works: Vec<&'a WorkView>,
    /// The only session whose state counts.
    session: Option<&'a Session>,
    /// The turn of an agent, if one gets on with it right now.
    at_it: Option<StuckTurn>,
    /// Whether the story is in the last column.
    is_done: bool,
}

impl<'a> About<'a> {
    fn new(
        snapshot: &'a Snapshot,
        key: Option<&StoryKey>,
        prs: Vec<&'a Pr>,
        works: Vec<&'a WorkView>,
    ) -> Self {
        let session = newest_sessions(snapshot).find(|session| Some(&session.story) == key);
        let in_terminal = session.filter(|session| session.state.is_under_way());
        let in_terminal = in_terminal.map(|session| Some(session.agent.clone()));
        let by_itself = works.iter().find(|work| work.is_under_way());
        let by_itself = by_itself.map(|work| work.agent.clone());
        Self {
            snapshot,
            runs: RunIndex::new(snapshot),
            prs,
            works,
            session,
            at_it: in_terminal.or(by_itself).map(StuckTurn::Agent),
            is_done: false,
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
        unread.extend(s.is_cut.then_some(StuckUnread::Cut));
        WhyStuck { reasons, unread }
    }

    /// One that was closed says nothing once there is another one, or if the story is done
    /// without it.
    fn closed(&self) -> Option<StuckReason> {
        let is_closed = |pr: &&Pr| matches!(pr.state, PrState::Closed(_));
        let newest = self.prs.iter().max_by_key(|pr| pr.state.ended())?;
        let is_all = !self.is_done && self.prs.iter().all(is_closed);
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
        self.at_it.clone().unwrap_or(StuckTurn::You)
    }
}

/// Those of the site that is shown and that aren't over.
fn open_works(s: &Snapshot) -> impl Iterator<Item = &WorkView> {
    let works = s.works.iter().flatten();
    works.filter(|work| !work.phase.is_over() && s.is_same_site(work.account.as_ref()))
}

/// Without a repo, only the login tells an answer of GitHub from none.
fn knows_all_prs(s: &Snapshot) -> bool {
    let has_answered = !s.repos.is_empty() || s.github_me.is_some();
    has_answered && s.repos.iter().all(|repo| repo.knows_prs)
}
