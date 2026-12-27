//! What colleagues and pipelines did that the user wants to hear of.

use std::collections::HashSet;

use jiff::Timestamp;

use super::agents::reason_of_work;
use super::calls::{Call, Caller, Reason};
use super::index::Index;
use super::is_approved;
use super::runs::{failed_on_default_branch, is_on_default_branch};
use super::works::open_works;
use crate::domain::{Pr, Review, Run, Verdict};

pub(super) fn news(s: &Index) -> Vec<Call> {
    let open = s.prs.iter().filter(|pr| pr.is_open());
    let of_prs = open.flat_map(|pr| {
        let all = if s.is_me(&pr.author) {
            of_own_pr(s, pr)
        } else {
            wanted_review(s, pr).into_iter().collect()
        };
        all.into_iter().map(|(why, since)| Call {
            from: Caller::Pr(pr.id.clone()),
            about: name(pr),
            agent: None,
            why,
            since,
        })
    });
    of_prs.chain(failed_commits(s)).collect()
}

/// One call for all workflows that failed on the same commit.
fn failed_commits(s: &Index) -> Vec<Call> {
    let mut all: Vec<Call> = Vec::new();
    for run in failed_on_default_branch(s) {
        let from = commit(run);
        if let Some(known) = all.iter_mut().find(|call| call.from == from) {
            known.since = known.since.max(run.at);
            continue;
        }
        all.push(Call {
            from,
            about: short(&run.repo).into(),
            agent: None,
            why: Reason::Pipeline,
            since: run.at,
        });
    }
    all
}

fn commit(run: &Run) -> Caller {
    Caller::Commit(run.repo.clone(), run.head.clone())
}

/// Whose pipelines go on, of those that the user would hear of if they failed.
pub(super) fn pipelines_under_way(s: &Index) -> HashSet<Caller> {
    let own = s
        .prs
        .iter()
        .filter(|pr| pr.is_open() && s.is_me(&pr.author));
    let goes_on = |pr: &&Pr| {
        let states = s.run_index.check_states(pr);
        states.iter().any(|(state, _)| state.is_going_on())
    };
    let prs = own.filter(goes_on).map(|pr| Caller::Pr(pr.id.clone()));
    let runs = s.runs.iter().filter(|run| run.state.is_going_on());
    let runs = runs.filter(|run| is_on_default_branch(s, run));
    prs.chain(runs.map(commit)).collect()
}

/// GitHub doesn't always say when the user was asked, but not after the last change.
fn wanted_review(s: &Index, pr: &Pr) -> Option<(Reason, Timestamp)> {
    let review = pr.reviewers.iter().find(|x| s.waits_for_my_review(x))?;
    Some((Reason::YourReview, review.asked.unwrap_or(pr.updated)))
}

fn of_own_pr(s: &Index, pr: &Pr) -> Vec<(Reason, Timestamp)> {
    let is_with_agent = is_with_agent(s, pr);
    let answer = answer(s, pr).filter(|(why, _)| *why != Reason::Changes || !is_with_agent);
    // Comments come together with the answer that they belong to.
    let is_told = |at: Timestamp| answer.is_some_and(|(_, answered)| at <= answered);
    let comment = newest_comment(s, pr).filter(|at| !is_told(*at));
    let failed = failed_pipeline(s, pr).filter(|_| !is_with_agent);
    let comment = comment.map(|at| (Reason::Comment, at));
    let failed = failed.map(|at| (Reason::Pipeline, at));
    answer.into_iter().chain(comment).chain(failed).collect()
}

/// What the reviews of colleagues say together.
fn answer(s: &Index, pr: &Pr) -> Option<(Reason, Timestamp)> {
    let newest = |verdict| {
        let is_of_colleague = |r: &&Review| r.ai.is_none() && !s.is_me(&r.person);
        let theirs = pr.reviewers.iter().filter(is_of_colleague);
        let such = theirs.filter(|r| r.verdict == verdict);
        such.map(|r| r.asked.unwrap_or(pr.updated)).max()
    };
    if let Some(at) = newest(Verdict::ChangesRequested) {
        return Some((Reason::Changes, at));
    }
    let approved = newest(Verdict::Approved).filter(|_| is_approved(pr))?;
    Some((Reason::Approved, approved))
}

/// Of those that wait for an answer. What bots write comes in masses.
fn newest_comment(s: &Index, pr: &Pr) -> Option<Timestamp> {
    let open = pr.remarks.iter().flatten().filter(|x| x.open);
    let of_people = open.filter(|x| !x.from_ai && !x.is_bot && !s.is_me(&x.author));
    of_people.map(|x| x.at).max()
}

/// When the last one of those that failed has started. One without a time never did.
fn failed_pipeline(s: &Index, pr: &Pr) -> Option<Timestamp> {
    let states = s.run_index.check_states(pr).into_iter();
    let failed = states.filter(|(state, _)| state.has_failed());
    failed.filter_map(|(_, at)| at).max()
}

/// Whether an agent looks after changes and pipelines by itself, or stands still until the
/// user has answered it. Then it calls itself.
fn is_with_agent(s: &Index, pr: &Pr) -> bool {
    let Some(key) = &pr.story else {
        return false;
    };
    let mut works = open_works(s).filter(|work| work.story == *key);
    s.has_agent(key) || works.any(|work| reason_of_work(work).is_some())
}

/// Its story, or its number in the repo.
fn name(pr: &Pr) -> String {
    match &pr.story {
        Some(key) => key.0.clone(),
        None => format!("{}#{}", short(&pr.id.repo), pr.id.number),
    }
}

/// A repo without its owner.
fn short(repo: &str) -> &str {
    repo.rsplit_once('/').map_or(repo, |(_, name)| name)
}

#[cfg(test)]
mod tests;
