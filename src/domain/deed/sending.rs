//! Sending a pull request to the team before the agent's work on it is done.

use super::question::{Ask, find, point};
use super::{Deed, Errand};
use crate::domain::work::{
    Hold, Open, Phase, Step, Told, WorkId, WorkView, each_once, is_about_copilot,
};
use crate::domain::{AboutWork, Cleanliness, Flaw, PrId, Sha, Snapshot, ToTeam, quoted};

/// The user types it, so that no single key sends what isn't clean.
const OVERRIDE: &str = "override";
const PUSHES: &str = "cruisectl is pushing to it right now. Look at it again once that is done.";
/// The same if the push goes on only with the work.
const PUSH_STOPPED: &str =
    "Nobody knows yet whether the last push has arrived. Let the work go on first.";
const NOT_READ: &str = "Nobody has looked yet which criteria lack a proof, and what was accepted or \
    rejected. Look at it again in a moment.";

/// Why nothing goes to the team before the end of a push. A work that is held doesn't get
/// there by itself.
pub fn push_first(is_held: bool) -> &'static str {
    if is_held { PUSH_STOPPED } else { PUSHES }
}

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

/// The work on it, also if the team had it once.
fn work_on<'a>(id: &PrId, s: &'a Snapshot) -> Option<&'a WorkView> {
    let mut works = s.works.iter().flatten();
    works.find(|work| !work.phase.is_over() && work.pr.as_ref() == Some(id))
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
    if s.works.is_none() && !s.demo {
        notes.push("cruisectl doesn't know yet whether an agent works on it.".into());
    }
    if let Some(work) = work_on(id, s) {
        notes.extend((!is_read(errand)).then(|| NOT_READ.into()));
        notes.extend(about(work));
    }
    notes.extend(errand.team.iter().flat_map(ToTeam::needless));
    notes
}

/// Whether somebody has looked what the work on it has left as it is.
fn is_read(errand: &Errand) -> bool {
    errand.team.as_ref().is_some_and(|team| team.work.is_some())
}

/// Nobody reads a big change to the end, and an agent writes one in no time.
fn is_too_big(errand: &Errand) -> bool {
    let team = errand.team.as_ref();
    team.is_some_and(|team| team.size.is_too_big())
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
        (None, Phase::Clean | Phase::WithTeam) => {}
        // Said below.
        (None, Phase::Doing(_)) if work.step == Some(Step::Push) => {}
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
    if work.step == Some(Step::Push) {
        lines.push(push_first(work.hold.is_some()).into());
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
pub(super) fn with_word(ask: Ask, errand: &Errand, s: &Snapshot) -> Ask {
    let work = sent(&errand.deed).and_then(|(id, head)| Some((id, head, work_on(id, s)?)));
    let is_fine =
        |id, head, work| is_read(errand) && !is_too_big(errand) && is_done(id, head, work, s);
    match (ask, work) {
        (Ask::Yes(question), Some((id, head, work))) if !is_fine(id, head, work) => Ask::Word {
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
                Cleanliness::Unknown(gaps) => !gaps.is_empty() && gaps.iter().all(is_about_copilot),
            }
    });
    let is_settled = match &work.hold {
        // Whoever has the folder knows what is in it.
        Some(hold) => *hold == Hold::TakenOver,
        None => matches!(work.phase, Phase::Clean | Phase::WithTeam) && work.left.is_none(),
    };
    is_clean && is_settled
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
    let known = about.flat_map(AboutWork::points).cloned();
    let asked = work.hold.iter().flat_map(Hold::points);
    let told = Told {
        left: work.left.clone(),
        points: each_once(flaws.iter().map(as_point).chain(known).chain(asked)),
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
