//! Sending a pull request to the team before the agent's work on it is done.

use super::question::{Ask, find, point};
use super::{Deed, Errand};
use crate::domain::work::{Hold, Open, Phase, Told, WorkId, WorkView, is_about_copilot};
use crate::domain::{Cleanliness, Flaw, PrId, Sha, Snapshot, quoted};

/// The user types it, so that no single key sends what isn't clean.
const OVERRIDE: &str = "override";

/// The pull request, if the deed gives a draft to the team.
fn sent(deed: &Deed) -> Option<(&PrId, &Sha)> {
    match deed {
        Deed::SetDraft {
            pr,
            head,
            draft: false,
        } => Some((pr, head)),
        _ => None,
    }
}

/// The work on it, as long as the team doesn't have it.
fn work_on<'a>(id: &PrId, s: &'a Snapshot) -> Option<&'a WorkView> {
    let mut works = s.works.iter().flatten();
    works.find(|work| {
        let is_open = !work.phase.is_over() && work.phase != Phase::WithTeam;
        is_open && work.pr.as_ref() == Some(id)
    })
}

/// What the state on GitHub doesn't say, one line each.
pub(super) fn notes(errand: &Errand, s: &Snapshot) -> Vec<String> {
    let Some((id, _)) = sent(&errand.deed) else {
        return Vec::new();
    };
    let mut notes = match &errand.team {
        Some(team) => team.lines(),
        None => vec!["Nobody has looked whom GitHub also asks by itself.".into()],
    };
    if s.works.is_none() {
        notes.push("cruisectl doesn't know yet whether an agent works on it.".into());
    }
    notes.extend(work_on(id, s).into_iter().flat_map(about));
    notes
}

/// Why the work isn't done, if it isn't.
fn about(work: &WorkView) -> Vec<String> {
    let mut lines = Vec::new();
    let mut own_words = Vec::new();
    match (&work.hold, work.phase) {
        (Some(Hold::TakenOver), _) => {
            lines.push("You have its work folder. What you haven't pushed isn't in it.".into());
        }
        (Some(Hold::Paused), _) => lines.push("You have paused it.".into()),
        (Some(hold), _) => {
            lines.push(format!("It has a question for you: {hold}"));
            lines.extend(hold.details().iter().map(|detail| point(&detail)));
            own_words.extend(hold.unsaid());
        }
        (None, Phase::Clean) => {}
        (None, Phase::Doing(step)) => {
            let step = work.step.unwrap_or(step);
            lines.push(format!(
                "cruisectl still works on it: {step}. That stops then."
            ));
        }
        (None, _) => {
            let wait = work.wait.as_ref();
            let wait = wait.map(|wait| format!(" {}.", wait.why));
            let wait = wait.unwrap_or_default();
            lines.push(format!("cruisectl hasn't looked at it to the end.{wait}"));
        }
    }
    if let Some(left) = &work.left {
        lines.push(format!("GitHub doesn't have everything of it. {left}"));
        lines.extend(left.details().iter().map(|detail| point(&detail)));
        own_words.extend(left.unsaid());
    }
    own_words.dedup();
    lines.extend(own_words.iter().map(|words| quoted(words)));
    lines
}

/// Only what the loop calls clean goes out with a single key. The question has every flaw by
/// now.
pub(super) fn with_word(ask: Ask, deed: &Deed, s: &Snapshot) -> Ask {
    let work = sent(deed).and_then(|(id, head)| Some((id, head, work_on(id, s)?)));
    match (ask, work) {
        (Ask::Yes(question), Some((id, head, work))) if !is_done(id, head, work, s) => Ask::Word {
            question: format!("{question}\nType {OVERRIDE} to send it all the same."),
            word: OVERRIDE.into(),
        },
        (ask, _) => ask,
    }
}

fn is_done(id: &PrId, head: &Sha, work: &WorkView, s: &Snapshot) -> bool {
    let is_clean = find(id, s).is_some_and(|pr| {
        pr.head == *head
            && match &pr.clean {
                Cleanliness::Clean(clean) => clean == head,
                Cleanliness::NotClean { .. } => false,
                Cleanliness::Unknown(gaps) => {
                    !gaps.is_empty() && gaps.iter().all(is_about_copilot)
                }
            }
    });
    let has_ended = work.phase == Phase::Clean && work.hold.is_none() && work.left.is_none();
    // Whoever has the folder knows what is in it.
    is_clean && (has_ended || work.hold == Some(Hold::TakenOver))
}

/// The work on this pull request, and what the user has read about it in the question.
pub fn told_to(errand: &Errand, s: &Snapshot) -> Option<(WorkId, Told)> {
    let (id, head) = sent(&errand.deed)?;
    let work = work_on(id, s)?;
    let pr = find(id, s).filter(|pr| pr.head == *head);
    let flaws = pr.map_or(&[][..], |pr| match &pr.clean {
        Cleanliness::NotClean { flaws, .. } => flaws,
        Cleanliness::Clean(_) | Cleanliness::Unknown(_) => &[],
    });
    let about = errand.team.iter().flat_map(|team| &team.work);
    let findings = about.flat_map(|about| &about.findings);
    let findings = findings.map(|(id, _)| Open::Finding(id.clone()));
    let told = Told {
        left: work.left.clone(),
        points: flaws.iter().map(as_point).chain(findings).collect(),
    };
    Some((work.id, told))
}

fn as_point(flaw: &Flaw) -> Open {
    match flaw {
        Flaw::Weakened(id) => Open::Weakened(id.clone()),
        Flaw::Conflict => Open::Conflict(Vec::new()),
        Flaw::CheckFailed(name)
        | Flaw::CheckCancelled(name)
        | Flaw::FailedInRun { check: name, .. } => Open::Check {
            name: name.clone(),
            run: None,
            job: None,
        },
        Flaw::OpenAiRemark(id) => Open::Remark(id.clone()),
    }
}
