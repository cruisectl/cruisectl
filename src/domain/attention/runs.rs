//! Which pipeline runs need you.

use jiff::Timestamp;

use super::index::Index;
use super::{WorkItem, item_of_pr, work_item};
use crate::domain::{Check, CheckState, ItemRef, Run, RunState};

/// As long as nobody knows what it is for.
const DEPLOYMENT: &str = "deployment waits";

/// How the default branch is mostly called, as long as nobody knows its name.
const USUAL_NAMES: [&str; 2] = ["main", "master"];

pub(super) fn run_reasons(s: &Index) -> impl Iterator<Item = WorkItem> {
    s.runs
        .iter()
        .filter(|run| !s.run_index.is_superseded(run))
        .filter_map(|run| run_reason(s, run))
}

/// Deployments of open pull requests whose run isn't known. Only the pull request
/// can be named then, and once is enough.
pub(super) fn check_reasons(s: &Index) -> impl Iterator<Item = WorkItem> {
    let waits = |check: &Check| check.state == CheckState::AwaitingApproval;
    let open = s.prs.iter().filter(|pr| pr.is_open());
    // Most have none, and to sort out the others takes longer.
    let open = open.filter(move |pr| pr.checks.iter().any(waits));
    open.filter_map(move |pr| {
        let mut others = s.run_index.other_checks(pr).into_iter().filter(waits);
        let first = others.next()?;
        let since = others.chain([first]).filter_map(|check| check.at).min();
        let since = since.unwrap_or(Timestamp::MAX);
        Some(work_item(item_of_pr(s, pr), DEPLOYMENT, since))
    })
}

fn run_reason(s: &Index, run: &Run) -> Option<WorkItem> {
    let reason = match run.state {
        RunState::WaitingForApproval => deployment(run),
        _ if has_failed_on_default_branch(s, run) => {
            format!("{} failed on {}", run.workflow, run.branch)
        }
        _ => return None,
    };
    Some(work_item(ItemRef::Run(run.id), reason, run.at))
}

/// Short, because the title of the row needs the room.
fn deployment(run: &Run) -> String {
    match run.waits_for.as_deref().unwrap_or_default() {
        [] => DEPLOYMENT.into(),
        [name] => format!("deploy to {name} waits"),
        [first, others @ ..] => format!("deploy to {first} and {} more waits", others.len()),
    }
}

/// Those that count, and that no agent works on.
pub(super) fn failed_on_default_branch<'a>(s: &'a Index) -> impl Iterator<Item = &'a Run> {
    let counts = s.runs.iter().filter(|run| !s.run_index.is_superseded(run));
    counts.filter(|run| has_failed_on_default_branch(s, run))
}

fn has_failed_on_default_branch(s: &Index, run: &Run) -> bool {
    run.state.has_failed() && is_on_default_branch(s, run) && !agent_works_on(s, run)
}

pub(super) fn is_on_default_branch(s: &Index, run: &Run) -> bool {
    let repo = s.repos.iter().find(|repo| repo.id == run.repo);
    match repo.and_then(|repo| repo.default_branch.as_ref()) {
        Some(branch) => run.branch == *branch,
        None => USUAL_NAMES.contains(&run.branch.as_str()),
    }
}

/// Whether the run belongs to a pull request whose story an agent is working on.
fn agent_works_on(s: &Index, run: &Run) -> bool {
    s.prs
        .iter()
        .filter(|pr| pr.story.as_ref().is_some_and(|key| s.has_agent(key)))
        .any(|pr| s.run_index.runs_of(pr).any(|other| other.id == run.id))
}
