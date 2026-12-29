//! What the user reads about a work before its pull request goes to the team.

use super::Works;
use super::findings::Findings;
use crate::domain::review::{About, Decision, FindingState, Reply};
use crate::domain::weakened::{SeenChange, WeakChange};
use crate::domain::work::{Open, Work, WorkId};
use crate::domain::{AboutWork, Answered, Left, PrId};
use crate::store::{Loaded, Note, NoteKind, SavedWork};

/// So many files say what a change is about.
const MOST_NAMES: usize = 5;
/// So many parts that the story doesn't need are named. The rest is only counted.
const MOST_NEEDLESS: usize = 5;

pub(super) const CHECKS: &str = "which weakened checks you accepted";
pub(super) const FINDINGS: &str = "all that our reviewer has found and what became of it";

impl Works {
    /// `None` if no work is on this pull request.
    pub async fn left_as_it_is(&self, pr: &PrId) -> Option<(WorkId, AboutWork)> {
        let is_on_it = |work: &Work| work.pr.as_ref() == Some(pr) && !work.phase.is_over();
        let mut states = self.states().into_iter();
        let saved = states.find(|state| is_on_it(&state.saved.work))?.saved;
        let book = &self.hub.outside.book;
        let notes = book.notes(NoteKind::Finding, saved.work.id).await;
        Some((saved.work.id, about(&saved, notes.ok().as_ref())))
    }
}

/// `notes` are what reviews have found, or `None` if nobody can read them.
pub(super) fn about(saved: &SavedWork, notes: Option<&Loaded<Note>>) -> AboutWork {
    let checks = saved.beside.weakened.as_deref();
    let found = notes.map(|notes| Findings::of(notes, &saved.work));
    let is_complete = found.as_ref().is_some_and(|found| found.is_complete);
    let unread = [(checks.is_none(), CHECKS), (!is_complete, FINDINGS)];
    let unread = unread.into_iter().filter(|(is_so, _)| *is_so);
    let mut about = AboutWork {
        accepted: checks
            .unwrap_or_default()
            .iter()
            .filter_map(accepted)
            .collect(),
        left_out: saved.work.left_out.clone(),
        unread: unread.map(|(_, what)| what.into()).collect(),
        ..AboutWork::default()
    };
    let found = found.as_ref();
    // A comment is only among them if somebody has rejected it.
    for (point, finding) in found.iter().flat_map(|found| found.known()) {
        match (&finding.decision, &finding.state) {
            (Some(Decision::Rejects(reason)), _)
            | (
                _,
                FindingState::Rejected {
                    reason,
                    reply: Reply::Agrees,
                },
            ) => add_rejected(&mut about, found, point, reason.as_str()),
            (_, FindingState::Rejected { reason, .. }) => {
                let left = left(found, point, Some(reason.as_str()));
                about.disputed.push(left);
            }
            (_, FindingState::Gone { .. }) => {}
            _ => about.findings.push(left(found, point, None)),
        }
    }
    let mut needless = 0;
    about.findings.retain(|left| {
        needless += usize::from(left.is_needless);
        !left.is_needless || needless <= MOST_NEEDLESS
    });
    about.more_needless = needless.saturating_sub(MOST_NEEDLESS);
    if let Some(review) = found.and_then(Findings::review) {
        let cut = review.left_out;
        about.more_needless += cut.needless;
        let more = (cut.high + cut.low).saturating_sub(cut.needless);
        let points = if more == 1 { "point" } else { "points" };
        let note =
            || format!("Our reviewer named {more} more {points} that cruisectl didn't keep.");
        about.notes.extend((more > 0).then(note));
    }
    for settled in found.iter().flat_map(|found| found.settled()) {
        if let Some(Answered::Rejected(reason)) = &settled.answer {
            let point = Open::Remark(settled.remark.clone());
            add_rejected(&mut about, found, point, reason);
        }
    }
    // No review has these, so nobody has agreed with the agent but the user, if they left it.
    // What a merge lacks isn't on GitHub yet, and has a question of its own.
    let rejected = saved.work.rejected.iter();
    for old in rejected.filter(|old| !matches!(old.point, Open::Lost(_))) {
        if found.is_some_and(|found| found.is_left(&old.point)) {
            add_rejected(&mut about, found, old.point.clone(), &old.reason);
        } else if !is_named(&about, &old.point) {
            let left = left(found, old.point.clone(), Some(&old.reason));
            about.disputed.push(left);
        }
    }
    about
}

/// The first reason counts, since the user has the first word.
fn add_rejected(about: &mut AboutWork, found: Option<&Findings>, point: Open, reason: &str) {
    if !is_named(about, &point) {
        about.rejected.push(left(found, point, Some(reason)));
    }
}

fn is_named(about: &AboutWork, point: &Open) -> bool {
    let mut known = about.rejected.iter().chain(&about.disputed);
    known.any(|left| left.point == *point)
}

fn left(found: Option<&Findings>, point: Open, reason: Option<&str>) -> Left {
    let mut known = found.iter().flat_map(|found| found.known());
    let finding = known.find(|(its, _)| *its == point);
    Left {
        what: found.and_then(|found| found.words_of(&point)),
        is_needless: finding.is_some_and(|(_, finding)| finding.about == About::NotNeeded),
        point,
        reason: reason.map(Into::into),
    }
}

pub(super) fn accepted(seen: &SeenChange) -> Option<Left> {
    let agreed = seen.agreed.as_ref()?;
    let what = match &seen.change {
        WeakChange::Check(weak) => {
            let line = weak.line.map(|line| format!(", line {line}"));
            format!("{}{}: {}", weak.path, line.unwrap_or_default(), weak.words)
        }
        WeakChange::Controls(controls) => {
            let names = controls.files.iter().map(|file| &*file.path);
            let names: Vec<&str> = names.take(MOST_NAMES).collect();
            let more = controls.files.len() - names.len() + controls.more;
            let more = (more > 0).then(|| format!(" and {more} more"));
            let names = names.join(", ");
            let what = if controls.are_only_named() {
                "Files that checks may use"
            } else if controls.has_named() {
                "Files that control the checks, or that checks may use"
            } else {
                "Files that control the checks"
            };
            format!("{what}: {names}{}", more.unwrap_or_default())
        }
    };
    Some(Left {
        point: Open::Weakened(seen.change.id().clone()),
        what: Some(what),
        reason: Some(agreed.reason.clone()),
        is_needless: false,
    })
}
