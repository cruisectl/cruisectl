//! Who has to do what next.

use jiff::Timestamp;

use super::shorten::name as short;
use super::subject::Subject;
use super::words::{count, open_threads};
use super::work::agent;
use crate::domain::work::{Hold, Phase, WorkView};
use crate::domain::{
    Flaw, How, MergeBlock, Person, Pr, Readiness, RunState, Session, SessionState, Verdict, Wants,
    asks_to_clarify, is_mergeable,
};
use crate::ui::text::clean;

const GITHUB: &str = "GitHub";
const CLARIFY: &str = "Clarify the story";

/// Whose turn it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Something stands still until the user has done it.
    Yours,
    /// Theirs, and what they are called.
    Theirs(String),
    /// Nobody waits for it. The user can begin with it whenever they like.
    Free,
}

/// What is seen of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitGoes {
    On,
    /// Nobody knows whether it goes on.
    Quiet,
    NotYet,
}

#[derive(Debug)]
pub struct Wait {
    pub whose: Whose,
    pub what: String,
    pub since: Option<Timestamp>,
    /// Whether somebody was asked for this and can be too late.
    pub is_asked: bool,
    pub goes: WaitGoes,
    /// Whether it is the merge, so that nothing has to come before it.
    pub is_merge: bool,
}

impl Wait {
    fn new(whose: Whose, what: impl Into<String>, since: Option<Timestamp>) -> Self {
        Self {
            whose,
            what: what.into(),
            since,
            is_asked: false,
            goes: WaitGoes::NotYet,
            is_merge: false,
        }
    }

    fn asked(self) -> Self {
        Self {
            is_asked: true,
            ..self
        }
    }

    fn that_goes(self, goes: WaitGoes) -> Self {
        Self { goes, ..self }
    }

    fn going_on(self, goes_on: bool) -> Self {
        let goes = if goes_on {
            WaitGoes::On
        } else {
            WaitGoes::NotYet
        };
        self.that_goes(goes)
    }

    pub fn is_yours(&self) -> bool {
        self.whose == Whose::Yours
    }

    /// Whoever else has to act.
    pub fn other(&self) -> Option<&str> {
        match &self.whose {
            Whose::Theirs(name) => Some(name),
            Whose::Yours | Whose::Free => None,
        }
    }
}

/// What everybody has to do.
pub fn waits(subject: &Subject) -> Vec<Wait> {
    let works = subject.works.iter();
    let mut waits: Vec<Wait> = works.filter_map(|work| wait_for_work(work)).collect();
    // Of a done story, only a work that nobody has ended counts.
    if !subject.is_done() {
        waits.extend(subject.newest_session().and_then(wait_for_agent));
        for pr in subject.prs.iter().filter(|pr| pr.is_open()) {
            waits.extend(waits_for_pr(subject, pr));
        }
        if let Some(story) = subject.story
            && asks_to_clarify(subject.snapshot, story)
        {
            waits.push(Wait::new(Whose::Yours, CLARIFY, None));
        }
        if waits.is_empty() {
            waits.extend(next_step(subject));
        }
    }
    waits
}

pub fn waits_for_pr(subject: &Subject, pr: &Pr) -> Vec<Wait> {
    let mut waits = waits_for_author(subject, pr);
    waits.extend(waits_for_reviewers(subject, pr));
    waits.extend(waits_for_runs(subject, pr));
    if pr.merge.blocks().contains(&MergeBlock::InQueue) {
        let what = format!("Merges #{} when its turn comes", pr.id.number);
        waits.push(Wait::new(Whose::Theirs(GITHUB.into()), what, None));
    }
    waits
}

/// Of a pull request that the team has, the rest of the page says who has to do what.
fn wait_for_work(work: &WorkView) -> Option<Wait> {
    let agent = short(&agent(work));
    let theirs = || Whose::Theirs(agent.clone());
    let (whose, what) = match (work.phase, &work.hold) {
        (Phase::Merged | Phase::Dropped, _) => return None,
        (_, Some(Hold::Paused)) => (Whose::Yours, format!("Let {agent} go on")),
        (_, Some(Hold::TakenOver)) => (Whose::Yours, "Build it, you have taken over".into()),
        (_, Some(_)) => (Whose::Yours, format!("Answer {agent}")),
        _ if work.trouble.is_some() => (Whose::Yours, format!("Help {agent}, it is stuck")),
        (Phase::Clean, None) => (Whose::Yours, "Send it to the team".into()),
        (Phase::WithTeam, None) => return None,
        (Phase::Queued, None) => (theirs(), "Waits to begin".into()),
        (Phase::Checking, None) => (theirs(), "Waits for GitHub".into()),
        (Phase::Doing(_), None) if work.wait.is_some() => (theirs(), "Waits".into()),
        (Phase::Doing(step), None) => (theirs(), step.to_string()),
    };
    let goes_on = matches!(work.phase, Phase::Doing(_)) && work.wait.is_none();
    Some(Wait::new(whose, what, Some(work.since)).going_on(goes_on))
}

/// `None` if the user has stopped it, and so knows about it.
fn wait_for_agent(session: &Session) -> Option<Wait> {
    let agent = short(&session.agent);
    let theirs = || Whose::Theirs(agent.clone());
    let (whose, what, goes) = match &session.state {
        SessionState::Working => (theirs(), "Works on it".into(), WaitGoes::On),
        // It may wait for something, but doesn't tell.
        SessionState::Running { quiet_since: None } => (theirs(), "Runs".into(), WaitGoes::On),
        SessionState::Running { .. } => (theirs(), "Is quiet".into(), WaitGoes::Quiet),
        SessionState::Limited(limit) if limit.goes_on => {
            let what = "Waits for its usage limit".into();
            (theirs(), what, WaitGoes::NotYet)
        }
        SessionState::Ended(How::Stopped) => return None,
        state => {
            let what = match state {
                SessionState::Waiting(why) => wish(why.wants, &agent),
                SessionState::Limited(_) => format!("Go on with {agent} after its limit"),
                SessionState::Failed(_) => format!("Help {agent}, it failed"),
                SessionState::Stalled => format!("Help {agent}, it stalled"),
                SessionState::Finished => format!("Check what {agent} did"),
                _ => format!("Check on {agent}, it ended"),
            };
            (Whose::Yours, what, WaitGoes::NotYet)
        }
    };
    Some(Wait::new(whose, what, Some(session.since)).that_goes(goes))
}

fn wish(wants: Wants, agent: &str) -> String {
    match wants {
        Wants::Unknown | Wants::Answer => format!("Answer {agent}"),
        Wants::Permission => format!("Give {agent} permission"),
        Wants::Login => format!("Log in {agent}"),
        Wants::Turn => format!("Go on with {agent}"),
        Wants::GoOn => format!("Go on with {agent} after its limit"),
    }
}

/// The number comes before any name, so that it stays if a row is cut.
///
/// While an agent works on the pull request, only comments and nothing else is
/// left to its author.
fn waits_for_author(subject: &Subject, pr: &Pr) -> Vec<Wait> {
    let author = turn_of(subject, &pr.author);
    let number = pr.id.number;
    let wait = |what: String, since| Wait::new(author.clone(), what, Some(since));
    let mut waits = Vec::new();
    let remarks = pr.remarks.iter().flatten();
    let open: Vec<_> = remarks
        .filter(|c| !c.from_ai && c.open && c.author.id != pr.author.id)
        .collect();
    if let Some(oldest) = open.iter().map(|comment| comment.at).min() {
        let comments = count(open.len(), "comment", "comments");
        waits.push(wait(format!("Answer {comments} on #{number}"), oldest).asked());
    }
    if let Some(open) = pr.unread_threads() {
        let what = format!("Look at {} on #{number}", open_threads(open));
        waits.push(wait(what, pr.updated).asked());
    }
    if subject.is_agent_working() {
        return waits;
    }
    let states = subject.run_index.check_states(pr).into_iter();
    let failed = states.filter(|(state, _)| state.has_failed());
    // One that has no time comes before all others.
    if let Some(newest) = failed.map(|(_, at)| at).max() {
        let what = format!("Fix the checks of #{number}");
        waits.push(Wait::new(author.clone(), what, newest));
    }
    let is_cut_off = |run: &Progress| matches!(run.state, RunState::Cancelled | RunState::Stale);
    for run in all_runs(subject, pr).into_iter().filter(is_cut_off) {
        let what = if run.is_of_service {
            format!("Look at {} on GitHub", run.workflow)
        } else {
            format!("Run again for #{number}: {}", run.workflow)
        };
        waits.push(Wait::new(author.clone(), what, run.at));
    }
    for review in &pr.reviewers {
        if review.verdict == Verdict::ChangesRequested {
            let wish = match turn_of(subject, &review.person) {
                Whose::Theirs(reviewer) => format!("{reviewer} wants"),
                Whose::Yours | Whose::Free => "You want".into(),
            };
            let what = format!("Change #{number} as {wish}");
            waits.push(wait(what, pr.updated));
        }
    }
    waits.extend(hurdles(pr).into_iter().map(|what| wait(what, pr.updated)));
    if waits.is_empty() && is_mergeable(pr) {
        waits.push(Wait {
            is_merge: true,
            ..wait(format!("Merge #{number}"), pr.updated)
        });
    }
    // It may be nothing to fix, so it doesn't hide the merge.
    let flaws = pr.clean.flaws().iter();
    let of_ai = flaws.filter(|flaw| matches!(flaw, Flaw::OpenAiRemark(_)));
    let of_ai = of_ai.count();
    if of_ai > 0 {
        let comments = count(of_ai, "comment", "comments");
        waits.push(wait(
            format!("Look at {comments} of an AI on #{number}"),
            pr.updated,
        ));
    }
    waits
}

/// What else the author has to do before the merge, as far as nobody was asked to.
fn hurdles(pr: &Pr) -> Vec<String> {
    let number = pr.id.number;
    let by = pr.merge.blocks();
    let is_blocked = |block| by.contains(&block);
    let lacks_approval = is_blocked(MergeBlock::ReviewMissing)
        || is_blocked(MergeBlock::CodeOwnerMissing)
        || is_blocked(MergeBlock::LastPushNotApproved);
    // Whoever has to answer already is waited for, and nobody reviews a draft.
    let is_open_to_review = !pr.draft
        && !pr
            .reviewers
            .iter()
            .any(|review| matches!(review.verdict, Verdict::Waiting | Verdict::ChangesRequested));
    let hurdles = [
        (
            pr.has_conflict(),
            format!("Resolve the conflicts of #{number}"),
        ),
        (
            is_blocked(MergeBlock::Behind),
            format!("Bring #{number} up to date"),
        ),
        (
            lacks_approval && is_open_to_review,
            format!("Ask for a review of #{number}"),
        ),
    ];
    let hurdles = hurdles.into_iter().filter(|(is_there, _)| *is_there);
    hurdles.map(|(_, what)| what).collect()
}

fn waits_for_reviewers(subject: &Subject, pr: &Pr) -> Vec<Wait> {
    let waiting = pr
        .reviewers
        .iter()
        .filter(|r| r.verdict == Verdict::Waiting);
    let wait = |review: &crate::domain::Review| {
        let what = format!("Review #{}", pr.id.number);
        let whose = if review.is_team {
            Whose::Theirs(short(&review.name()))
        } else {
            turn_of(subject, &review.person)
        };
        Wait::new(whose, what, review.asked).asked()
    };
    waiting.map(wait).collect()
}

fn waits_for_runs(subject: &Subject, pr: &Pr) -> Vec<Wait> {
    let wait = |run: Progress| {
        let workflow = run.workflow;
        let number = pr.id.number;
        let (whose, what) = match run.state {
            RunState::Running => (Whose::Theirs(workflow), format!("Runs for #{number}")),
            RunState::Queued => {
                let what = format!("Waits to start for #{number}");
                (Whose::Theirs(workflow), what)
            }
            RunState::WaitingForApproval => (Whose::Yours, format!("Approve {workflow}")),
            RunState::ActionRequired | RunState::Other => {
                (Whose::Yours, format!("Look at {workflow} on GitHub"))
            }
            _ => return None,
        };
        let is_running = run.state == RunState::Running;
        Some(Wait::new(whose, what, run.at).going_on(is_running))
    };
    let runs = all_runs(subject, pr).into_iter();
    runs.filter_map(wait).collect()
}

/// A run, as far as it matters who has to do something about it.
struct Progress {
    workflow: String,
    /// Another service than GitHub Actions, where nobody can start it again from here.
    is_of_service: bool,
    state: RunState,
    at: Option<Timestamp>,
}

/// The runs that count, and those that only their checks tell about.
fn all_runs(subject: &Subject, pr: &Pr) -> Vec<Progress> {
    let (known, _) = subject.runs_of(pr);
    let known = known.into_iter().map(|run| Progress {
        workflow: short(&run.workflow),
        is_of_service: false,
        state: run.state,
        at: Some(run.at),
    });
    let mut unknown: Vec<(Option<u64>, Progress)> = Vec::new();
    for check in subject.run_index.other_checks(pr) {
        let state = check.state.into();
        let same = unknown
            .iter_mut()
            .find(|(id, _)| id.is_some() && *id == check.run);
        if let Some((_, run)) = same {
            run.at = run.at.into_iter().chain(check.at).min();
            if weight(state) < weight(run.state) {
                run.state = state;
            }
            continue;
        }
        let run = Progress {
            workflow: short(check.workflow.as_ref().unwrap_or(&check.name)),
            is_of_service: check.run.is_none(),
            state,
            at: check.at,
        };
        unknown.push((check.run, run));
    }
    known
        .chain(unknown.into_iter().map(|(_, run)| run))
        .collect()
}

/// The lightest job says how its run stands: what somebody has to do comes first,
/// then what goes on, and how it ended last.
fn weight(state: RunState) -> u8 {
    match state {
        RunState::WaitingForApproval => 0,
        RunState::ActionRequired | RunState::Other => 1,
        RunState::Running => 2,
        RunState::Queued => 3,
        RunState::Failed | RunState::TimedOut | RunState::StartupFailure => 4,
        RunState::Cancelled | RunState::Stale => 5,
        RunState::Passed | RunState::Neutral | RunState::Skipped => 6,
    }
}

/// The next step where nothing is going on, so nobody waits for it.
fn next_step(subject: &Subject) -> Option<Wait> {
    let free = |person: &Person| match turn_of(subject, person) {
        Whose::Yours => Whose::Free,
        theirs => theirs,
    };
    let Some(story) = subject.story else {
        let pr = subject.prs.iter().find(|pr| pr.is_open())?;
        let what = format!("Go on with #{}", pr.id.number);
        return Some(Wait::new(free(&pr.author), what, None));
    };
    let has_open = subject.prs.iter().any(|pr| pr.is_open());
    let mut over = subject.prs.iter().filter(|_| !has_open);
    let is_merged = over.clone().any(|pr| pr.is_merged());
    let closed = over.next().filter(|_| !is_merged);
    let done = subject.snapshot.done_column();
    let done = done.and_then(|at| subject.snapshot.columns.get(at));
    let is_unclear = matches!(story.readiness, Readiness::Unclear(_)) && subject.is_unstarted();
    let what = match (&story.readiness, done, closed) {
        (_, Some(done), _) if is_merged => format!("Move the story to {}", clean(&done.name)),
        (.., Some(pr)) => {
            let number = pr.id.number;
            format!("Go on with the story, #{number} was closed without a merge")
        }
        _ if is_unclear => CLARIFY.into(),
        (Readiness::TooBig(_), ..) if subject.is_unstarted() => "Split the story".into(),
        _ if story.assignee.is_none() => "Take the story".into(),
        _ if subject.is_unstarted() => "Start the story".into(),
        _ => "Go on with the story".into(),
    };
    let whose = story.assignee.as_ref().map_or(Whose::Free, free);
    Some(Wait::new(whose, what, None))
}

fn turn_of(subject: &Subject, person: &Person) -> Whose {
    if subject.is_me(person) {
        Whose::Yours
    } else {
        Whose::Theirs(short(&person.name))
    }
}
