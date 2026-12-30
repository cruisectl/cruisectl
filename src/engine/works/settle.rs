//! What the user has to read before they settle what a work can't go on without.

use super::findings::Findings;
use super::outside::Failure;
use crate::clean::{clean, clean_code, clean_code_line, clean_lines};
use crate::domain::review::{AiFinding, Decision, FindingPlace, FindingState, Said};
use crate::domain::weakened::{
    ControlFile, ControlFileNamer, Controls, LinePart, SeenChange, WeakChange, Weakened,
};
use crate::domain::work::{
    AskedChange, AskedLoss, AskedPoint, Dispute, Echo, Hold, LeftWithout, LossNow, LostChange,
    LostFile, LostInMerge, Need, Open, PersonsAnswer, PersonsAnswers, RefusedNote, SeenFinding,
    SeenReview, ToSettle, Unsettled, WeakId, cut_to_room, loss_of,
};
use crate::store::{Loaded, Note, SavedWork};

/// `None` if a yes to go on is all that it needs, or if it asks nothing. `notes` are what
/// reviews have found.
/// `lost` is what the merge in the folder lacks now.
pub(super) fn to_settle(
    saved: &SavedWork,
    notes: &Loaded<Note>,
    lost: &Result<LostInMerge, Failure>,
) -> Option<ToSettle> {
    let work = &saved.work;
    if work.phase.is_over() {
        return None;
    }
    let dispute = |points: &[Open]| safe_dispute(Findings::of(notes, work).dispute(work, points));
    let wrong_words = work.wrong_words();
    let what = match &work.hold {
        Some(Hold::Weakened(checks)) => {
            let known = saved.beside.weakened.as_deref().unwrap_or_default();
            let asked = checks.iter().map(|id| asked_change(id, known));
            Unsettled::Weakened(asked.collect())
        }
        Some(Hold::Needs(Need::Disputed(points))) => Unsettled::Disputed(dispute(points)),
        Some(Hold::Needs(Need::LinesLost { files, .. })) => {
            Unsettled::Lost(asked_losses(files, lost))
        }
        Some(Hold::Needs(Need::NotesRefused(_))) => {
            Unsettled::Notes(work.refused_notes.iter().map(safe_note).collect())
        }
        _ if !wrong_words.is_empty() => Unsettled::WrongWords(dispute(&wrong_words)),
        Some(hold) => match hold.findings_to_leave() {
            left if left.is_empty() => return None,
            left => Unsettled::Left(dispute(&left)),
        },
        None => return None,
    };
    Some(ToSettle {
        since: work.since,
        what,
    })
}

fn asked_losses(all: &[LeftWithout], lost: &Result<LostInMerge, Failure>) -> Vec<AskedLoss> {
    let mut taken: Vec<&LostFile> = all.iter().map(|left| &left.file).collect();
    let mut asked = Vec::new();
    for left in all {
        let now = match lost {
            Err(failure) => LossNow::Unread(clean(&failure.why)),
            Ok(now) => {
                let its = loss_of(&left.file, &now.changes, |other| taken.contains(&other));
                let mut agreed = now.agreed.iter();
                match its {
                    Some(change) => {
                        taken.push(&change.file);
                        LossNow::Lacks(safe_loss(change))
                    }
                    None if agreed.any(|file| file.name == left.file.name) => LossNow::Agreed,
                    None => LossNow::Nothing,
                }
            }
        };
        asked.push(AskedLoss {
            file: left.file.clone(),
            now,
            reason: left.reason.as_deref().map(clean),
        });
    }
    // Only now: what the user has decided already needs no room.
    cut_to_room(asked.iter_mut().filter_map(|one| match &mut one.now {
        LossNow::Lacks(change) => Some(change),
        _ => None,
    }));
    asked
}

fn safe_loss(change: &LostChange) -> LostChange {
    let mut change = change.clone();
    make_safe(&mut change);
    change
}

/// The lines are code that others wrote, for a user who compares them with the file.
pub(in crate::engine) fn make_safe(change: &mut LostChange) {
    for place in &mut change.places {
        for line in place.missing.iter_mut().chain(&mut place.still_there) {
            *line = clean_code_line(line);
        }
    }
    for (path, _) in &mut change.elsewhere {
        *path = clean_code(path);
    }
}

fn asked_change(id: &WeakId, known: &[SeenChange]) -> AskedChange {
    let change = known.iter().find(|seen| seen.change.id() == id);
    AskedChange {
        id: id.clone(),
        change: change.map(|seen| safe_change(&seen.change)),
    }
}

/// The ID stays, since the answer names it.
pub(in crate::engine) fn safe_change(change: &WeakChange) -> WeakChange {
    match change {
        WeakChange::Check(weak) => WeakChange::Check(Weakened {
            id: weak.id.clone(),
            kind: weak.kind,
            path: clean_code(&weak.path),
            line: weak.line,
            is_old_line: weak.is_old_line,
            was: clean_code(&weak.was),
            now: clean_code(&weak.now),
            words: clean_code(&weak.words),
        }),
        WeakChange::Controls(controls) => WeakChange::Controls(Controls {
            id: controls.id.clone(),
            files: controls.files.iter().map(safe_file).collect(),
            more: controls.more,
        }),
    }
}

fn safe_file(file: &ControlFile) -> ControlFile {
    let mut file = file.clone();
    file.path = clean_code(&file.path);
    file.old_path = file.old_path.as_deref().map(clean_code);
    if let Some(ControlFileNamer::File(path)) = &mut file.named_by {
        *path = clean_code(path);
    }
    for words in &mut file.words {
        *words = clean_code(words);
    }
    for line in &mut file.lines {
        for part in line.below.iter_mut().flatten().chain(&mut line.parts) {
            let LinePart { text, .. } = part;
            *text = clean_code(text);
        }
    }
    file
}

/// The ID and the note stay as they are, since the answer names them. The UI cleans what it
/// shows of them.
fn safe_note(refused: &RefusedNote) -> RefusedNote {
    let reason = refused.reason.as_deref().map(clean);
    RefusedNote {
        reason: reason.filter(|reason| !reason.trim().is_empty()),
        ..refused.clone()
    }
}

/// What was saved can be damaged, so nobody trusts that it was cleaned before.
fn safe_dispute(dispute: Dispute) -> Dispute {
    let points = dispute.points.into_iter().map(|asked| AskedPoint {
        finding: asked.finding.and_then(safe_finding),
        criterion: asked.criterion.as_deref().map(clean_lines),
        reason: asked.reason.as_deref().map(clean),
        answers: PersonsAnswers {
            shown: asked.answers.shown.iter().map(safe_answer).collect(),
            ..asked.answers
        },
        echo: Echo {
            bot: asked.echo.bot.as_deref().map(clean),
            stranger: asked.echo.stranger.as_deref().map(clean),
            editor: asked.echo.editor.as_deref().map(clean),
        },
        ..asked
    });
    Dispute {
        by: dispute.by.as_deref().map(clean),
        points: points.collect(),
        checked: dispute.checked.iter().map(|text| clean(text)).collect(),
        ..dispute
    }
}

/// The same for what is on the page of a work.
pub(super) fn safe_review(review: SeenReview) -> SeenReview {
    let all = review.findings.len();
    let findings = review.findings.into_iter().filter_map(|one| {
        Some(SeenFinding {
            finding: safe_finding(one.finding)?,
            criterion: one.criterion.as_deref().map(clean_lines),
        })
    });
    let findings: Vec<SeenFinding> = findings.collect();
    SeenReview {
        by: review.by.as_deref().map(clean),
        has_lost_parts: review.has_lost_parts || findings.len() < all,
        findings,
        ..review
    }
}

fn safe_answer(answer: &PersonsAnswer) -> PersonsAnswer {
    PersonsAnswer {
        name: clean(&answer.name),
        text: clean_lines(&answer.text),
        editor: answer.editor.as_deref().map(clean),
        ..*answer
    }
}

/// `None` if it says nothing.
fn safe_finding(finding: AiFinding) -> Option<AiFinding> {
    let safe = |said: &Said| Said::of(said.as_str());
    Some(AiFinding {
        // It can be a comment, which can be longer than what our reviewer writes.
        words: Said::of_comment(finding.words.as_str(), false)?,
        more: finding.more.as_ref().and_then(safe),
        place: finding.place.map(|place| FindingPlace {
            path: clean_code(&place.path),
            ..place
        }),
        state: match finding.state {
            FindingState::Rejected { reason, reply } => FindingState::Rejected {
                reason: safe(&reason)?,
                reply,
            },
            state => state,
        },
        decision: match finding.decision {
            Some(Decision::Rejects(reason)) => safe(&reason).map(Decision::Rejects),
            decision => decision,
        },
        ..finding
    })
}
