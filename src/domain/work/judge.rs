//! What the state of a pull request means for its work.

use super::copilot::is_about_copilot;
use super::points::{
    checks_to_fix, each_once, fixable_points, is_for_agent, page_of, places, startup_failures,
};
use super::progress::Fingerprint;
use super::rules::TIME_TO_START;
use super::{
    Facts, FirstError, MERGES, Need, Open, RERUNS, ROUNDS, Standstill, WeakId, Why, Work, title,
    trying,
};
use crate::domain::{
    CheckState, Cleanliness, CopilotReview, Evidence, Flaw, Gap, NextStep, cleanliness,
};

/// What to do next for a commit that was pushed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Wait(Why),
    /// Somebody has to give a reason for these, or they have to go.
    Weakened(Vec<WeakId>),
    /// Our reviewer hasn't read this commit, or has to read it once more.
    Review,
    /// The review by Copilot that the work was to get isn't there.
    AskCopilot,
    /// Starts a run again that has got as far as this attempt.
    Rerun {
        run: u64,
        attempt: u32,
    },
    /// Gives the pull request another title, since a check refuses the one that it has.
    Retitle,
    Fix(Vec<Open>),
    /// The other points that are open, in case that an agent has to help.
    MergeMain(Vec<Open>),
    /// Nobody has tried the app of this commit, or it has to be tried once more.
    Try,
    Clean,
    Ask(Need),
}

/// Never answers `Clean` unless [`cleanliness()`] does, or unless all that it misses is a review
/// by Copilot that this work does without.
pub fn judge(work: &Work, facts: &Facts) -> Verdict {
    let e = &facts.evidence;
    if work.pushed.as_ref() != Some(&e.head) {
        return Verdict::Wait(Why::OtherHead);
    }
    if !facts.weakened.is_empty() {
        return Verdict::Weakened(facts.weakened.clone());
    }
    let orders = (work.open.iter().filter(|open| open.order().is_some())).cloned();
    // Until the user has decided about a comment, no agent may touch what it is about.
    let is_asked =
        |point: &Open| matches!(point, Open::Remark(_)) && facts.disputes.contains(point);
    let points = points(work, fixable_points(work, facts)).into_iter();
    let open: Vec<Open> = orders
        .chain(points.filter(|point| !is_asked(point)))
        .collect();
    if e.conflict == Some(true) {
        return if work.counts.merges >= MERGES {
            Verdict::Ask(Need::MergesUsed)
        } else {
            Verdict::MergeMain(open)
        };
    }
    let (flaws, gaps) = match cleanliness(e) {
        Cleanliness::Clean(_) => (Vec::new(), Vec::new()),
        Cleanliness::NotClean { flaws, gaps } => (flaws, gaps),
        Cleanliness::Unknown(gaps) => (Vec::new(), gaps),
    };
    let is_missed = |gap: &Gap| !work.copilot.ignores(gap, work.pushed.as_ref());
    let gaps: Vec<Gap> = gaps.into_iter().filter(is_missed).collect();
    // That more checks can start says the least: an outage beside it would stay hidden.
    let (early, others): (Vec<&Gap>, Vec<&Gap>) =
        gaps.iter().partition(|gap| **gap == Gap::JustChanged);
    let mut waits = others.into_iter().chain(early);
    let is_new = facts.since_push < TIME_TO_START && !starts_no_check(work, facts);
    if let Some(why) = waits.find_map(|gap| passes(gap, is_new)) {
        return Verdict::Wait(why);
    }
    if let Some(why) = facts.title_waits {
        return Verdict::Wait(why);
    }
    if title::may_repair(work, facts) {
        return Verdict::Retitle;
    }
    if work.reviewed != work.pushed {
        return Verdict::Review;
    }
    if facts.findings.is_none() {
        return Verdict::Wait(Why::OwnReview);
    }
    // The others go along if an agent starts anyway.
    let has_work = open.iter().any(is_for_agent);
    let of_title = || {
        let runs = title::stale_runs(work, facts).into_iter();
        // After a fix, all checks start anew by themselves.
        let mut again = runs
            .filter(|_| !has_work)
            .map(|run| start_again(work, e, run));
        again.find(|verdict| !matches!(verdict, Verdict::Ask(_)))
    };
    let rerun = rerun(work, e, &flaws, &gaps).or_else(of_title);
    match rerun {
        Some(verdict @ (Verdict::Rerun { .. } | Verdict::Wait(_))) => verdict,
        _ if has_work => fix(work, facts, open),
        Some(verdict) => verdict,
        None if facts.wants_review => Verdict::Review,
        None => match disputes(work, facts) {
            disputes if disputes.is_empty() => {
                let elsewhere = failed_elsewhere(work, facts).map(Verdict::Ask);
                let copilot = || copilot(work, facts, &gaps);
                let next = elsewhere.or_else(copilot);
                next.unwrap_or_else(|| without_points(work, facts, &flaws, gaps))
            }
            disputes => Verdict::Ask(Need::Disputed(disputes)),
        },
    }
}

/// The failed checks that aren't runs of GitHub Actions. Nobody but their page knows why.
fn failed_elsewhere(work: &Work, facts: &Facts) -> Option<Need> {
    let failed = checks_to_fix(work, facts);
    let mut failed = failed.iter().filter(|check| check.run.is_none());
    let check = failed.next()?;
    let others = failed.map(|other| other.name.clone());
    Some(Need::CheckElsewhere {
        name: check.name.clone(),
        page: page_of(check),
        more: each_once(others.filter(|name| *name != check.name)),
    })
}

/// What the review by Copilot still needs, if this commit was to get one. It is only looked at
/// when nothing else is open, since a fix makes a new commit.
fn copilot(work: &Work, facts: &Facts, gaps: &[Gap]) -> Option<Verdict> {
    if !work.copilot.is_expected(work.pushed.as_ref()) {
        return None;
    }
    match facts.copilot {
        CopilotReview::Finished => None,
        CopilotReview::Waiting => Some(Verdict::Wait(Why::CopilotReview)),
        // Waiting doesn't help if there is more than cruisectl reads. The gap says so.
        CopilotReview::NotRead if gaps.iter().any(is_for_person) => None,
        CopilotReview::NotRead => Some(Verdict::Wait(Why::Unreachable)),
        CopilotReview::None
        | CopilotReview::Old
        | CopilotReview::Refused(_)
        | CopilotReview::BrokeOff(_)
        | CopilotReview::Unclear(_) => Some(Verdict::AskCopilot),
    }
}

/// What only the user can settle. A finding that counts although the agent has rejected it
/// belongs to these: it would be left out of every fix, and nobody would notice.
pub(super) fn disputes(work: &Work, facts: &Facts) -> Vec<Open> {
    let findings = trying::open_findings(facts).map(Open::Finding);
    let rejected = findings.filter(|point| is_rejected(work, point));
    let mut all = facts.disputes.clone();
    all.extend(rejected.filter(|point| !facts.disputes.contains(point)));
    all
}

/// Why it is too early to say anything, if the gap may close soon.
/// `is_new` says whether its checks may only have to start.
fn passes(gap: &Gap, is_new: bool) -> Option<Why> {
    match gap {
        Gap::StillRunning(_) => Some(Why::ChecksRunning),
        Gap::AiReviewPending(_) if is_about_copilot(gap) => Some(Why::CopilotReview),
        Gap::AiReviewPending(_) => Some(Why::AiReview),
        Gap::SourceFailed(_) => Some(Why::Unreachable),
        Gap::RequiredMissing(_) | Gap::NoCheckRan if is_new => Some(Why::ChecksStarting),
        // It changed so short a time ago that a check can still appear.
        Gap::JustChanged => Some(Why::ChecksStarting),
        Gap::MergeStatePending => Some(Why::Conflicts),
        gap if gap.next_step() == NextStep::Wait => Some(Why::Unreachable),
        _ => None,
    }
}

/// The answer about cancelled runs. A question only counts if there is nothing
/// to fix.
fn rerun(work: &Work, e: &Evidence, flaws: &[Flaw], gaps: &[Gap]) -> Option<Verdict> {
    let named = |name: &str, state| {
        let places = places(e, name, |check| check.state == state);
        let runs: Vec<Option<u64>> = places.iter().map(|check| check.run).collect();
        if runs.is_empty() { vec![None] } else { runs }
    };
    let of_flaws = flaws.iter().flat_map(|flaw| match flaw {
        Flaw::CheckCancelled(name) => with_name(name, named(name, CheckState::Cancelled)),
        Flaw::FailedInRun { check, run, .. } => with_name(check, vec![Some(*run)]),
        Flaw::Weakened(_) | Flaw::Conflict | Flaw::CheckFailed(_) | Flaw::OpenAiRemark(_) => {
            Vec::new()
        }
    });
    let of_gaps = gaps.iter().flat_map(|gap| match gap {
        Gap::CancelledThenSkipped { check, run } => with_name(check, vec![Some(*run)]),
        Gap::CheckStale(name) => with_name(name, named(name, CheckState::Stale)),
        _ => Vec::new(),
    });
    let answers: Vec<Verdict> = of_flaws
        .chain(of_gaps)
        .map(|(name, run)| match run {
            Some(run) => start_again(work, e, run),
            None => Verdict::Ask(Need::CheckNeedsYou(name)),
        })
        .collect();
    let rank = |verdict: &Verdict| match verdict {
        Verdict::Rerun { .. } => 0,
        Verdict::Wait(_) => 1,
        _ => 2,
    };
    answers.into_iter().min_by_key(rank)
}

fn with_name(name: &str, runs: Vec<Option<u64>>) -> Vec<(String, Option<u64>)> {
    runs.into_iter().map(|run| (name.to_owned(), run)).collect()
}

fn start_again(work: &Work, e: &Evidence, run: u64) -> Verdict {
    let checks = e.checks.iter().chain(e.runs.iter().flatten());
    let attempts = checks.filter(|check| check.run == Some(run));
    let attempt = attempts
        .filter_map(|check| check.attempt)
        .max()
        .unwrap_or(0);
    let before = work.reruns.iter().find(|reruns| reruns.run == run);
    match before {
        // GitHub doesn't show the new attempt yet.
        Some(before) if attempt <= before.attempt => Verdict::Wait(Why::ChecksRunning),
        Some(before) if before.times >= RERUNS => Verdict::Ask(Need::RerunsUsed { run }),
        _ => Verdict::Rerun { run, attempt },
    }
}

/// A fix, unless the ones before show that it leads nowhere.
fn fix(work: &Work, facts: &Facts, open: Vec<Open>) -> Verdict {
    let now = fingerprints(work, facts);
    let before = work
        .past
        .iter()
        .filter(|mark| mark.has_fix && work.tree() != Some(&mark.tree))
        .flat_map(|mark| &mark.failures);
    if work.round >= ROUNDS {
        Verdict::Ask(Need::RoundsUsed(open))
    } else if before.into_iter().any(|old| now.contains(old)) {
        let sign = Standstill::SameFailure;
        Verdict::Ask(Need::NoProgress { sign, open })
    } else {
        Verdict::Fix(open)
    }
}

fn without_points(work: &Work, facts: &Facts, flaws: &[Flaw], gaps: Vec<Gap>) -> Verdict {
    let e = &facts.evidence;
    let failed = flaws.iter().find_map(|flaw| match flaw {
        Flaw::CheckFailed(name) if !startup_failures(e, name) => Some(name.clone()),
        _ => None,
    });
    let has_reason = |flaw: &Flaw| match flaw {
        Flaw::OpenAiRemark(id) => is_rejected(work, &Open::Remark(id.clone())),
        _ => false,
    };
    let waits_for_answers = !flaws.is_empty() && flaws.iter().all(has_reason);
    let has_failed = matches!(cleanliness(e), Cleanliness::NotClean { .. });
    if let Some(name) = failed {
        Verdict::Ask(Need::CheckNeedsYou(name))
    } else if gaps.iter().any(is_for_person) || starts_no_check(work, facts) {
        Verdict::Ask(Need::Unproven(gaps))
    } else if waits_for_answers {
        Verdict::Wait(Why::Answers)
    } else if has_failed || !gaps.is_empty() {
        Verdict::Wait(Why::ChecksDown)
    } else if trying::wants_trial(work, facts) {
        Verdict::Try
    } else {
        Verdict::Clean
    }
}

/// Whether nothing has checked this commit, and nothing the one before either, although there
/// was time for it. Then the repo has no checks, or they are off, and none will come.
fn starts_no_check(work: &Work, facts: &Facts) -> bool {
    let is_older = |commit| Some(commit) != work.pushed.as_ref();
    work.unchecked.as_ref().is_some_and(is_older) && has_read_no_check(facts)
}

pub(super) fn has_no_check(facts: &Facts) -> bool {
    let runs = facts.evidence.runs.iter().flatten();
    facts.evidence.checks.is_empty() && runs.count() == 0
}

/// The same, and GitHub did answer.
pub(super) fn has_read_no_check(facts: &Facts) -> bool {
    facts.evidence.runs.is_some()
        && has_no_check(facts)
        && gaps_of(facts).contains(&Gap::NoCheckRan)
}

fn is_for_person(gap: &Gap) -> bool {
    gap.next_step() == NextStep::AskPerson
}

/// The first errors of the checks that an agent can fix.
pub(super) fn fingerprints(work: &Work, facts: &Facts) -> Vec<Fingerprint> {
    let failed = checks_to_fix(work, facts);
    let is_open = |error: &&FirstError| failed.iter().any(|check| error.is_of(check));
    let errors = facts.errors.iter().filter(is_open);
    errors
        .filter_map(|error| Fingerprint::of(&error.check, &error.text))
        .collect()
}

/// The points without those that the agent has rejected.
pub(super) fn points(work: &Work, all: Vec<Open>) -> Vec<Open> {
    let is_open = |point: &Open| !is_rejected(work, point);
    all.into_iter().filter(is_open).collect()
}

pub(super) fn is_rejected(work: &Work, point: &Open) -> bool {
    work.rejected.iter().any(|old| old.point == *point)
}

pub(super) fn is_running(facts: &Facts) -> bool {
    let gaps = gaps_of(facts);
    gaps.iter().any(|gap| matches!(gap, Gap::StillRunning(_)))
}

fn gaps_of(facts: &Facts) -> Vec<Gap> {
    match cleanliness(&facts.evidence) {
        Cleanliness::Clean(_) => Vec::new(),
        Cleanliness::NotClean { gaps, .. } | Cleanliness::Unknown(gaps) => gaps,
    }
}
