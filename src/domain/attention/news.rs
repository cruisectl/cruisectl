//! What colleagues and pipelines did that the user wants to hear of.

use jiff::{SignedDuration, Timestamp};

use super::agents::reason_of_work;
use super::calls::{Call, Caller, Failures, Pipeline, Reason};
use super::index::Index;
use super::is_approved;
use super::runs::{agent_works_on, is_on_default_branch};
use super::works::open_works;
use crate::domain::{Pr, PrId, RemarkHead, Review, Verdict};

/// So much later, a comment is still a part of the answer that it was sent with.
const SENT_TOGETHER: SignedDuration = SignedDuration::from_secs(10);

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
    of_prs.collect()
}

/// Those that the user wants to hear of when they fail. While an agent takes care of one, it
/// is left out.
pub(super) fn pipelines(s: &Index) -> Vec<Pipeline> {
    let own = s
        .prs
        .iter()
        .filter(|pr| pr.is_open() && s.is_me(&pr.author));
    let own = own.filter(|pr| !is_with_agent(s, pr));
    let mut all: Vec<Pipeline> = own.filter_map(|pr| of_newest_commit(s, pr)).collect();
    let on_default = s.runs.iter().filter(|run| is_on_default_branch(s, run));
    for run in on_default.filter(|run| !agent_works_on(s, run)) {
        let has_failed = run.state.has_failed() && !s.run_index.is_superseded(run);
        let new = Pipeline {
            from: Caller::DefaultBranch(run.repo.clone()),
            about: short(&run.repo).into(),
            what: run.series.clone(),
            commit: run.head.clone(),
            failed: has_failed.then_some(Failures {
                count: 1,
                since: Some(run.at),
            }),
        };
        let since = |x: &Pipeline| x.failed.and_then(|failed| failed.since);
        let is_same = |x: &&mut Pipeline| (&x.from, &x.what) == (&new.from, &new.what);
        match all.iter_mut().find(is_same) {
            // The newest failure says the most, and a run beside it can be fine.
            Some(known) if since(&new) > since(known) => *known = new,
            Some(_) => {}
            None => all.push(new),
        }
    }
    all
}

/// `None` as long as nobody knows how it stands: nothing runs for it yet, or some of its
/// checks weren't read and the others don't fail.
fn of_newest_commit(s: &Index, pr: &Pr) -> Option<Pipeline> {
    let all = s.run_index.newest_check_states(pr);
    let failed = all.iter().filter(|(state, _)| state.has_failed());
    let since = failed.clone().filter_map(|(_, at)| *at).max();
    let count = failed.count();
    let is_known = count > 0 || !all.is_empty() && !pr.clean.lacks_checks();
    is_known.then(|| Pipeline {
        from: Caller::Pr(pr.id.clone()),
        about: name(pr),
        what: pr.head.0.clone(),
        commit: pr.head.clone(),
        failed: (count > 0).then_some(Failures { count, since }),
    })
}

/// GitHub's first answer doesn't say yet when the user was asked. Until then nobody knows
/// whether that is news.
fn wanted_review(s: &Index, pr: &Pr) -> Option<(Reason, Timestamp)> {
    let review = pr.reviewers.iter().find(|x| s.waits_for_my_review(x))?;
    Some((Reason::YourReview, review.asked?))
}

fn of_own_pr(s: &Index, pr: &Pr) -> Vec<(Reason, Timestamp)> {
    let answers = answers(s, pr);
    let newest = answers.iter().filter_map(|review| review.asked).max();
    let answer = newest.map(|at| match answers[0].verdict {
        Verdict::Approved => (Reason::Approved, at),
        _ => (Reason::Changes, at),
    });
    let comment = newest_comment(s, pr, &answers).map(|at| (Reason::Comment, at));
    answer.into_iter().chain(comment).collect()
}

/// The reviews of colleagues that want changes, or else those that said yes if nobody still
/// has to answer. Changes are the turn of an agent if there is one.
fn answers<'a>(s: &Index, pr: &'a Pr) -> Vec<&'a Review> {
    let of = |verdict| {
        let theirs = pr.reviewers.iter();
        let theirs = theirs.filter(|x| x.ai.is_none() && !s.is_me(&x.person));
        let such = theirs.filter(|x| x.verdict == verdict);
        such.collect::<Vec<_>>()
    };
    let changes = of(Verdict::ChangesRequested);
    if !changes.is_empty() {
        return if is_with_agent(s, pr) {
            Vec::new()
        } else {
            changes
        };
    }
    if is_approved(pr) {
        of(Verdict::Approved)
    } else {
        Vec::new()
    }
}

/// Of those that wait for an answer and didn't come with one of these reviews. What bots
/// write comes in masses.
fn newest_comment(s: &Index, pr: &Pr, answers: &[&Review]) -> Option<Timestamp> {
    let is_part = |x: &RemarkHead| {
        let mut own = answers
            .iter()
            .filter(|review| review.person.id == x.author.id);
        own.any(|review| {
            review
                .asked
                .is_some_and(|at| x.shown_at() <= at + SENT_TOGETHER)
        })
    };
    let open = pr.remarks.iter().flatten().filter(|x| x.open);
    let of_people = open.filter(|x| !x.from_ai && !x.is_bot && !s.is_me(&x.author));
    of_people
        .filter(|x| !is_part(x))
        .map(RemarkHead::shown_at)
        .max()
}

/// The user's open pull requests where a comment waits for an answer, also one that came with
/// a review.
pub(super) fn commented(s: &Index) -> Vec<PrId> {
    let own = s
        .prs
        .iter()
        .filter(|pr| pr.is_open() && s.is_me(&pr.author));
    let commented = own.filter(|pr| newest_comment(s, pr, &[]).is_some());
    commented.map(|pr| pr.id.clone()).collect()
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
