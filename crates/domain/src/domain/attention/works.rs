//! What the works of the automatic loop say. No story of another site counts here.

use super::index::Index;
use super::{WorkItem, WorkReason, item_of_pr, work_item};
use crate::domain::ItemRef;
use crate::domain::work::{Hold, Phase, WorkView};

/// Works that do nothing until the user acts.
pub(super) fn held_works(s: &Index) -> Vec<WorkItem> {
    let reason = |work: &WorkView| {
        let trouble = work.trouble.clone();
        let hold = || work.hold.as_ref().map(ToString::to_string);
        let is_clean = work.phase == Phase::Clean;
        let clean = || is_clean.then(|| "ready for the team".to_string());
        trouble.or_else(hold).or_else(clean)
    };
    items(s, reason)
}

pub(super) fn works_under_way(s: &Index) -> Vec<WorkItem> {
    items(s, |work| match work.phase {
        Phase::Doing(step) if work.is_under_way() && work.wait.is_none() => Some(step.to_string()),
        _ => None,
    })
}

/// Of a work that was split and its open part, only the part counts: it always says something in
/// one of the groups, and the other one waits for that.
pub(super) fn works_waiting(s: &Index) -> Vec<WorkItem> {
    let waits_for_other = |work: &WorkView| s.open_works().any(|other| work.waits_for(other));
    let reason = |work: &WorkView| match (work.phase, &work.wait) {
        (Phase::Queued, _) => Some("waits to begin".into()),
        (Phase::WithTeam, _) => Some("with the team".into()),
        (Phase::Doing(_) | Phase::Checking, Some(wait)) => Some(wait.why.to_string()),
        (Phase::Checking, None) => Some("waiting for GitHub".into()),
        _ => None,
    };
    items(s, |work| reason(work).filter(|_| !waits_for_other(work)))
}

fn items(s: &Index, reason: impl Fn(&WorkView) -> Option<String>) -> Vec<WorkItem> {
    let works = s.open_works().filter_map(|work| {
        let reason = reason(work)?;
        let hold = work.hold.as_ref().filter(|_| work.trouble.is_none());
        let kind = match hold {
            Some(Hold::AskPush | Hold::Weakened(_) | Hold::Needs(_)) => WorkReason::Question,
            Some(Hold::Paused | Hold::TakenOver) | None => WorkReason::Other,
        };
        Some(work_item(item_of_work(s, work), reason, work.since).of(kind))
    });
    works.collect()
}

/// A work is shown as its pull request is, and before there is one as its story. If neither
/// is here, it stands for itself.
pub(super) fn item_of_work(s: &Index, work: &WorkView) -> ItemRef {
    let pr = work.pr.as_ref();
    let pr = pr.and_then(|id| s.prs.iter().find(|pr| pr.id == *id));
    match (pr, s.story(&work.story)) {
        (Some(pr), _) => item_of_pr(s, pr),
        (None, Some(story)) => ItemRef::Story(story.key.clone()),
        (None, None) => ItemRef::Work(work.id),
    }
}
