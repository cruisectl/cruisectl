//! What is left to do at a pull request.

use super::{Facts, Open, Work, title};
use crate::clean::clean;
use crate::domain::checks::Outcome;
use crate::domain::{Check, CheckState, Cleanliness, Evidence, Flaw, cleanliness, newest};

/// In bytes.
const LONGEST_PAGE: usize = 300;

/// The points that an agent can do something about, but no conflict.
pub(super) fn fixable_points(work: &Work, facts: &Facts) -> Vec<Open> {
    let checks = checks_to_fix(work, facts);
    let remarks = flaws(&facts.evidence)
        .into_iter()
        .filter_map(|flaw| match flaw {
            Flaw::OpenAiRemark(id) => Some(Open::Remark(id)),
            _ => None,
        });
    let findings = facts.findings.iter().flatten().cloned().map(Open::Finding);
    let points = checks.iter().map(as_point).chain(remarks).chain(findings);
    each_once(points)
}

/// Everything that speaks against "clean", also what only the user can settle.
pub(super) fn all_points(work: &Work, facts: &Facts) -> Vec<Open> {
    let e = &facts.evidence;
    let weakened = facts.weakened.iter().cloned().map(Open::Weakened);
    let conflict = (e.conflict == Some(true)).then(|| Open::Conflict(Vec::new()));
    let is_bad = |check: &Check| check.state.outcome() == Outcome::Failed;
    let checks = flaws(e)
        .into_iter()
        .flat_map(|flaw| match flaw {
            Flaw::CheckFailed(name) | Flaw::CheckCancelled(name) => places(e, &name, is_bad),
            Flaw::FailedInRun { check, run, .. } => {
                places(e, &check, |place| is_bad(place) && place.run == Some(run))
            }
            Flaw::Weakened(_) | Flaw::Conflict | Flaw::OpenAiRemark(_) => Vec::new(),
        })
        .collect::<Vec<_>>();
    let checks = checks.iter().map(as_point);
    each_once(
        weakened
            .chain(conflict)
            .chain(checks)
            .chain(fixable_points(work, facts)),
    )
}

fn flaws(e: &Evidence) -> Vec<Flaw> {
    match cleanliness(e) {
        Cleanliness::NotClean { flaws, .. } => flaws,
        Cleanliness::Clean(_) | Cleanliness::Unknown(_) => Vec::new(),
    }
}

/// The failed checks that a change of the code can turn green.
pub(super) fn checks_to_fix(work: &Work, facts: &Facts) -> Vec<Check> {
    let of_title = title::about_title(work, facts);
    let mut checks = failed_checks(&facts.evidence);
    checks.retain(|check| !of_title.contains(check));
    checks
}

/// The checks that have failed by themselves, and not because of GitHub.
pub fn failed_checks(e: &Evidence) -> Vec<Check> {
    let is_fixable =
        |check: &Check| matches!(check.state, CheckState::Failed | CheckState::TimedOut);
    flaws(e)
        .into_iter()
        .flat_map(|flaw| match flaw {
            Flaw::CheckFailed(name) => places(e, &name, is_fixable),
            _ => Vec::new(),
        })
        .collect()
}

/// Whether the check only failed because GitHub couldn't start it.
pub(super) fn startup_failures(e: &Evidence, name: &str) -> bool {
    let failed = places(e, name, |check| check.state.outcome() == Outcome::Failed);
    let is_startup = |check: &Check| check.state == CheckState::StartupFailure;
    !failed.is_empty() && failed.iter().all(is_startup)
}

/// The newest checks and runs with this name that are as wanted.
pub(super) fn places(e: &Evidence, name: &str, is_wanted: impl Fn(&Check) -> bool) -> Vec<Check> {
    let checks = newest(e.checks.clone());
    let runs = newest(e.runs.clone().unwrap_or_default());
    let all = checks.into_iter().chain(runs);
    all.filter(|check| check.name == name && is_wanted(check))
        .collect()
}

/// Whether an agent can find out what to do about it. Only runs of GitHub Actions have a log,
/// and no agent starts for another check alone.
pub(super) fn is_for_agent(point: &Open) -> bool {
    !matches!(point, Open::Check { run: None, .. })
}

/// Where a check that isn't a run of GitHub Actions says more. `None` if a user or an agent
/// couldn't open that, or if it's too long to be shown as a whole. It stands in a question
/// without quotes, so nothing may follow it there that looks like words of ours.
pub fn page_of(check: &Check) -> Option<String> {
    let page = clean(check.url.as_deref()?);
    let mut starts = ["https://", "http://"].into_iter();
    let has_place = starts.any(|start| page.strip_prefix(start).is_some_and(|at| !at.is_empty()));
    let is_address = |sign: char| sign.is_ascii_graphic() && sign != '"';
    let is_whole = page.len() <= LONGEST_PAGE && page.chars().all(is_address);
    (check.run.is_none() && has_place && is_whole).then_some(page)
}

fn as_point(check: &Check) -> Open {
    Open::Check {
        name: check.name.clone(),
        run: check.run,
        job: check.job,
    }
}

pub(in crate::domain) fn each_once<T: PartialEq>(points: impl Iterator<Item = T>) -> Vec<T> {
    points.fold(Vec::new(), |mut all, point| {
        if !all.contains(&point) {
            all.push(point);
        }
        all
    })
}
