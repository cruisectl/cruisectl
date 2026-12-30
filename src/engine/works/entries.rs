//! What to write down about a work after something has happened.

use jiff::Timestamp;
use serde_json::json;
use uuid::Uuid;

use super::carry_out::TextNow;
use super::drive::{Mail, Outcome, Said};
use crate::domain::weakened::Agreed;
use crate::domain::work::{
    CheckWord, Event, Found, Hold, Need, Phase, Spent, Step, StepRecord, WeakId, Wish, Work,
};
use crate::store::{
    Beside, Note, NoteKind, StepLine, StepPart, StepResult, StoryCheck, TrialSecrets,
};

/// The version of the notes about accepted checks.
pub(super) const ACCEPTED: u32 = 1;

/// With what the step has told besides its end.
pub(super) fn learned(beside: &Beside, before: &Work, outcome: Option<&Outcome>) -> Beside {
    let mut beside = beside.clone();
    let Some(outcome) = outcome else {
        return beside;
    };
    if let Some((conversation, price)) = outcome.price {
        beside.set_price(conversation, price);
    }
    if let Some(run) = &outcome.run {
        beside.last_run = Some(run.clone());
        if outcome.ran_programs {
            beside.memory_ran_out = run.out_of_memory;
        }
    }
    if outcome.story.is_some() {
        beside.told.clone_from(&outcome.story);
    }
    if outcome.weakened.is_some() {
        beside.weakened.clone_from(&outcome.weakened);
    }
    if outcome.found_places.is_some() {
        beside.found_places.clone_from(&outcome.found_places);
    }
    if is_answered(before, &outcome.event) {
        beside.sent = None;
    }
    if outcome.checked.is_some() {
        let check = beside.check.take().unwrap_or_default();
        beside.check = Some(StoryCheck {
            story: outcome.checked.clone(),
            word: None,
            ..check
        });
    }
    beside
}

/// With the secrets that the user is asked about now. They are saved with the question, so
/// whoever goes on after it has said yes to them. If something else came first, such as a
/// takeover, nobody was asked.
pub(super) fn with_secrets(beside: Beside, outcome: Option<&Outcome>, after: &Work) -> Beside {
    let is_asked = matches!(&after.hold, Some(Hold::Needs(Need::StepFailed { .. })));
    let Some(outcome) = outcome.filter(|_| is_asked) else {
        return beside;
    };
    let mut beside = beside;
    if let Some(new) = &outcome.trial_secrets {
        let old = beside.trial_secrets.take();
        let old = old.filter(|old| old.reader == new.reader);
        let old = old.into_iter().flat_map(|old| old.files);
        let mut files: Vec<String> = old.chain(new.files.iter().cloned()).collect();
        files.sort();
        files.dedup();
        beside.trial_secrets = Some(TrialSecrets {
            files,
            ..new.clone()
        });
    }
    for file in &outcome.new_secrets {
        if !beside.known_secrets.contains(file) {
            beside.known_secrets.push(file.clone());
        }
    }
    beside
}

/// With what the text of its pull request is about.
pub(super) fn with_text(work: Work, outcome: Option<&Outcome>) -> Work {
    match outcome.and_then(|outcome| outcome.text.as_ref()) {
        Some(TextNow::About(criteria)) => Work {
            described_criteria: criteria.clone(),
            ..work
        },
        Some(TextNow::NotSent) => Work {
            described: None,
            described_criteria: None,
            ..work
        },
        None => work,
    }
}

/// Whether GitHub has said what became of a request to Copilot, or it surely never got one.
/// Only a request whose answer got lost has to be looked for.
fn is_answered(before: &Work, event: &Event) -> bool {
    let (Event::Ended { step: id, .. }
    | Event::Found {
        step: id,
        found: Found::Done(_),
        ..
    }) = event
    else {
        return false;
    };
    let is_it = |open: &StepRecord| open.step == Step::AskCopilot && open.id == *id;
    before.step.as_ref().is_some_and(is_it)
}

/// Without the note about a request to Copilot, if the user says that it never arrived or
/// doesn't want a review any more.
pub(super) fn without_request(
    beside: Beside,
    before: &Work,
    event: Option<&Event>,
    after: &Work,
) -> Beside {
    let is_wish = matches!(
        event,
        Some(Event::User(Wish::AskCopilot | Wish::WithoutCopilot))
    );
    let sent = beside.sent.filter(|_| !is_wish || before == after);
    Beside { sent, ..beside }
}

/// With the login that the user goes on as, if they were asked about that.
pub(super) fn with_login(beside: Beside, before: &Work, event: Option<&Event>) -> Beside {
    let mut beside = beside;
    if let Some(Event::User(Wish::GoAs { me, seen })) = event
        && before.may_change_login(*seen)
    {
        beside.act_for(me);
    }
    beside
}

/// With what the user said when they were asked whether the story is ready.
pub(super) fn with_word(
    beside: Beside,
    before: &Work,
    event: Option<&Event>,
    after: &Work,
    at: Timestamp,
) -> Beside {
    let mut beside = beside;
    let is_wanted = match event {
        Some(Event::User(Wish::CheckAgain)) => before != after,
        // They said how the answer has to look.
        Some(Event::User(Wish::SendBack(_))) => before.hold.is_some() && after.hold.is_none(),
        _ => false,
    };
    let is_check = after.phase == Phase::Doing(Step::Readiness);
    if is_check && (is_wanted || before.phase != after.phase) {
        // Another check begins, which has nothing to do with the last one.
        beside.check = None;
    }
    if let Some(word) = event.and_then(|event| CheckWord::of(before, event, after, at)) {
        beside.check.get_or_insert_default().word = Some(word);
    }
    beside
}

/// What to add about the steps between these two states of a work.
pub(super) fn lines(
    before: &Work,
    event: Option<&Event>,
    after: &Work,
    at: Timestamp,
) -> Vec<StepLine> {
    let id = |work: &Work| work.step.as_ref().map(|record| record.id);
    if id(before) == id(after) {
        return Vec::new();
    }
    let ended = id(before).map(|step| {
        let (result, spent) = result_of(step, event);
        let spent = spent.map(Box::new);
        let part = StepPart::Ended { result, spent, at };
        StepLine { step, part }
    });
    let began = after.step.clone().map(|record| StepLine {
        step: record.id,
        part: StepPart::Began(Box::new(record)),
    });
    ended.into_iter().chain(began).collect()
}

/// The checks that the user accepts with this, and why. Those that the work didn't ask
/// about aren't accepted.
pub(super) fn agreed(before: &Work, mail: &Mail, at: Timestamp) -> Option<(Vec<WeakId>, Agreed)> {
    let (Some(Hold::Weakened(weak)), Event::User(Wish::Accept(ids)), Said::Reason(reason)) =
        (&before.hold, &mail.event, &mail.said)
    else {
        return None;
    };
    let ids = weak.iter().filter(|id| ids.contains(id));
    let reason = reason.clone();
    Some((ids.cloned().collect(), Agreed { reason, at }))
}

/// They stay when the change is long gone from the files, so that nobody is asked twice.
pub(super) fn accepted(checks: &[WeakId], agreed: &Agreed) -> Vec<(NoteKind, Note)> {
    let notes = checks.iter().map(|WeakId(id)| Note {
        id: id.clone(),
        version: ACCEPTED,
        json: json!({ "reason": agreed.reason, "at": agreed.at }),
    });
    notes.map(|note| (NoteKind::Accepted, note)).collect()
}

fn result_of(id: Uuid, event: Option<&Event>) -> (StepResult, Option<Spent>) {
    match event {
        Some(Event::Ended { step, end, spent }) if *step == id => {
            (StepResult::Said(end.clone()), Some(*spent))
        }
        Some(Event::Found { step, found, spent }) if *step == id => {
            let result = match found {
                Found::Done(result) => StepResult::Seen(result.clone()),
                Found::NotDone | Found::ReadyPr => StepResult::NotDone,
                Found::ForeignCommit => StepResult::ForeignCommit,
                Found::ClosedPr(pr) => StepResult::ClosedPr(pr.clone()),
                Found::Unclear | Found::Failed { .. } => StepResult::Unknown,
            };
            (result, *spent)
        }
        _ => (StepResult::Unknown, None),
    }
}
