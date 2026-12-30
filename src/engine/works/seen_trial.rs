//! What somebody sees of the last trial of the app: on the page of the work, and in the pull
//! request.

use jiff::Timestamp;

use super::findings::{Findings, Trial};
use super::try_app::Seen;
use super::words::Words;
use super::{GONE, Works};
use crate::ai::Program;
use crate::clean::{clean, clean_lines};
use crate::domain::Sha;
use crate::domain::pr_text::{AppTrial, TrialCount, count_of};
use crate::domain::review::{AiFinding, Decision, FindingState, Reply, Said};
use crate::domain::trial::{TrialFinding, TrialOutcome};
use crate::domain::work::{
    AboutTrial, FindingId, FindingNow, PointTrial, SeenCriterion, SeenTrial, SeenTrialFinding,
    StepEnd, Work, WorkId, Yield,
};
use crate::store::{Loaded, Note, NoteKind, SavedWork, StepLine, StepPart, StepResult};

const NO_TRIAL: &str = "What the last trial of the app has shown can't be read any more.";
const NO_PICTURE: &str = "This picture can't be opened.";

impl Works {
    /// Where a picture of a trial is on this computer. An error is for the user.
    pub async fn picture(&self, work: WorkId, name: &str) -> Result<String, String> {
        let mut states = self.states().into_iter();
        if !states.any(|state| state.saved.work.id == work) {
            return Err(GONE.into());
        }
        let path = self.hub.outside.pictures.path_of(work, name).await;
        // Another program has to find it under exactly this name.
        let path = path.and_then(|path| path.into_os_string().into_string().ok());
        path.ok_or_else(|| NO_PICTURE.into())
    }
}

/// The newest one, for the page of the work. An error is for the user.
pub(super) fn seen_trial(
    work: &Work,
    notes: &Loaded<Note>,
    lines: &[StepLine],
) -> Result<Option<SeenTrial>, String> {
    let findings = Findings::of(notes, work);
    let Some(trial) = findings.newest_trial() else {
        // Whoever finds nothing to try has saved nothing either.
        let is_lost = last_trial(lines).is_some();
        return if is_lost {
            Err(NO_TRIAL.into())
        } else {
            Ok(None)
        };
    };
    let answer = &trial.answer;
    let head = work.pushed.as_ref();
    let known = match head {
        Some(head) => findings.earlier_trials(head),
        None => answer.findings.clone(),
    };
    let shown: Vec<SeenTrialFinding> = known.iter().filter_map(seen_finding).collect();
    let criteria = answer.criteria.iter().map(|one| SeenCriterion {
        words: trial
            .words
            .get(&one.criterion)
            .map(|text| clean_lines(text)),
        outcome: one.outcome,
        says: one.words.as_ref().map(safe),
    });
    Ok(Some(SeenTrial {
        by: trial.by.as_deref().map(name_of),
        commit: answer.commit.short(),
        is_old: head != Some(&answer.commit),
        at: last_trial(lines),
        about: trial.seen.as_ref().map(about),
        criteria: criteria.collect(),
        gone: known.len() - shown.len(),
        findings: shown,
        left_out: answer.left_out.high + answer.left_out.low,
        checked: answer.checked.iter().map(safe).collect(),
    }))
}

impl Trial {
    /// How it has seen this finding. `None` if it isn't one of its own.
    pub(super) fn asked(&self, id: &FindingId) -> Option<PointTrial> {
        let mut all = self.answer.findings.iter();
        let one = all.find(|one| one.finding.id == *id)?;
        Some(PointTrial {
            by: self.by.as_deref().map(clean),
            steps: one.steps.iter().map(safe).collect(),
            output: one.output.as_ref().map(safe),
            has_picture: one.picture.is_some(),
            checked: self.answer.checked.iter().map(safe).collect(),
            about: self.seen.as_ref().map(about),
        })
    }
}

/// When it was.
fn last_trial(lines: &[StepLine]) -> Option<Timestamp> {
    lines.iter().rev().find_map(|line| match &line.part {
        StepPart::Ended {
            result: StepResult::Said(StepEnd::Done(Yield::Tried)) | StepResult::Seen(Yield::Tried),
            at,
            ..
        } => Some(*at),
        _ => None,
    })
}

fn name_of(command: &str) -> String {
    let program = Program::named(command);
    program.map_or_else(|| clean(command), |program| program.name().into())
}

fn safe(said: &Said) -> String {
    clean_lines(said.as_str())
}

fn about(seen: &Seen) -> AboutTrial {
    let changed = seen.changed.as_ref();
    AboutTrial {
        has_started: seen.has_started,
        has_browser: seen.has_browser,
        changed: changed.map(|files| files.iter().map(|file| clean(file)).collect()),
        more_changed: seen.more_changed,
        lost_pictures: seen.lost_pictures,
    }
}

/// `None` if the agent doesn't see it any more.
fn seen_finding(known: &TrialFinding) -> Option<SeenTrialFinding> {
    Some(SeenTrialFinding {
        state: state_of(&known.finding)?,
        words: safe(&known.finding.words),
        steps: known.steps.iter().map(safe).collect(),
        output: known.output.as_ref().map(safe),
        picture: known.picture.as_deref().map(clean),
    })
}

fn state_of(finding: &AiFinding) -> Option<FindingNow> {
    Some(match (&finding.decision, &finding.state) {
        (_, FindingState::Gone { .. }) => return None,
        (Some(Decision::Rejects(_)), _) => FindingNow::Left,
        (_, FindingState::Fixed(_)) => FindingNow::SaidFixed,
        (Some(Decision::Wants), _) => FindingNow::Wanted,
        (None, FindingState::Open) => FindingNow::Open,
        (None, FindingState::Rejected { reply, .. }) => FindingNow::Rejected {
            is_agreed: *reply == Reply::Agrees,
        },
    })
}

impl Words {
    /// What the pull request says about the app of this commit. No text waits for it: what
    /// nobody can read is unknown.
    pub(super) async fn trial_for_text(&self, saved: &SavedWork, head: &Sha) -> AppTrial {
        let work = &saved.work;
        let Ok(notes) = self.book.notes(NoteKind::Finding, work.id).await else {
            return AppTrial::Unknown;
        };
        let known = Findings::of(&notes, work);
        if !known.is_complete {
            return AppTrial::Unknown;
        }
        if let Some(trial) = known.newest_trial().filter(|it| it.answer.commit == *head) {
            let findings = known.earlier_trials(head);
            return count(trial, &findings);
        }
        match self.sources.has_app(saved).await {
            Ok(false) => AppTrial::NoCommand,
            Ok(true) if work.tried.as_ref() != Some(head) => AppTrial::NotYet,
            Ok(true) | Err(_) => AppTrial::Unknown,
        }
    }
}

fn count(trial: &Trial, findings: &[TrialFinding]) -> AppTrial {
    let Some(seen) = &trial.seen else {
        return AppTrial::Unknown;
    };
    let mut count = count_of(findings.iter().map(|one| &one.finding));
    // Nobody can have fixed those that the work doesn't know.
    let left_out = trial.answer.left_out.high + trial.answer.left_out.low;
    count.found += left_out;
    count.open += left_out;
    if !seen.has_started {
        return AppTrial::NotStarted(count);
    }
    let of = |outcome: TrialOutcome| {
        let all = trial.answer.criteria.iter();
        all.filter(|one| one.outcome == outcome).count()
    };
    let changed = seen.changed.as_ref();
    AppTrial::Tried(TrialCount {
        works: of(TrialOutcome::Works),
        fails: of(TrialOutcome::Fails),
        untried: of(TrialOutcome::NotTried),
        had_no_browser: !seen.has_browser,
        changed: changed.map(|files| files.len() + seen.more_changed),
        findings: count,
    })
}
