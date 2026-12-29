//! What a work learns from its steps.

use uuid::Uuid;

use super::rules::LONGEST_STEP;
use super::turn::Turn;
use super::{
    Answer, Conversation, Files, Merged, Open, Rejection, Reruns, Settled, Spent, Step, StepRecord,
    Tree, Work, Yield,
};
use crate::clean::clean;
use crate::domain::Sha;

/// What the newest commit has in it. The user may have the folder by now, so
/// that is what was there when the commit began.
fn with_commit(files: Files, tree: Option<&Tree>) -> Files {
    let committed = tree.cloned();
    Files { committed, ..files }
}

impl Turn<'_> {
    /// What a step used up if nobody has told: the time since it began. Its
    /// price is unknown if an agent did it.
    pub(super) fn guess(self, record: &StepRecord) -> Spent {
        let time = self.now.duration_since(record.began).min(LONGEST_STEP);
        let seconds = u64::try_from(time.as_secs()).unwrap_or(0);
        let has_begun = record.attempt > 0;
        Spent {
            seconds: if has_begun {
                seconds.min(self.rules.step_seconds)
            } else {
                0
            },
            is_price_complete: !(has_begun && record.step.needs_agent()),
            ..Spent::default()
        }
    }
}

/// Adds what the open step has used up, once. An agent that has spoken or
/// taken a turn has a conversation to go on with.
pub(super) fn count(work: Work, id: Uuid, spent: Option<Spent>, has_spoken: bool) -> Work {
    let Some(record) = work.step.clone().filter(|record| record.id == id) else {
        return work;
    };
    let is_free = record.attempt == 0 || !record.step.needs_agent();
    let new = spent.filter(|_| !record.is_counted).map(|new| Spent {
        is_price_complete: new.is_price_complete && (is_free || new.micro_dollars.is_some()),
        ..new
    });
    let has_turns = spent
        .and_then(|spent| spent.turns)
        .is_some_and(|turns| turns > 0);
    let theirs = record.before.conversation.map(|theirs| theirs.id);
    let conversation = work.conversation.map(|known| Conversation {
        is_started: known.is_started || theirs == Some(known.id) && (has_spoken || has_turns),
        ..known
    });
    let step = StepRecord {
        is_counted: record.is_counted || new.is_some(),
        ..record
    };
    Work {
        spent: work.spent.plus(new.unwrap_or_default()),
        step: Some(step),
        conversation,
        ..work
    }
}

/// The work with what the step gave, apart from the files that are in the folder
/// now. `None` if that doesn't belong to the step, which proves nothing then.
pub(super) fn learn(work: Work, record: &StepRecord, result: &Yield) -> Option<Work> {
    let is_same = |sha: &Sha| record.before.head.as_ref() == Some(sha);
    let work = match (record.step, result) {
        (Step::Folder, Yield::Folder { base, tree }) => Work {
            base: Some(base.clone()),
            // If it was there before, it may have more in it.
            files: if work.files == Files::default() {
                Files::of_start(tree)
            } else {
                work.files
            },
            ..work
        },
        (Step::Build | Step::Fix, Yield::Files { answers, .. })
        | (Step::Fix, Yield::Reworded { answers, .. }) => Work {
            rejected: rejected(&work, record, answers),
            ..work.without_less()
        },
        (Step::Commit, Yield::Commit(commit)) => Work {
            head: commit.clone().or(work.head),
            files: with_commit(work.files, record.before.tree.as_ref()),
            ..work
        },
        (Step::Commit, Yield::CommitWithout { commit, left_out }) => Work {
            head: Some(commit.clone()),
            left_out: [&work.left_out[..], left_out].concat(),
            files: with_commit(work.files, record.before.tree.as_ref()),
            ..work
        },
        (Step::Push, Yield::Pushed(commit)) if is_same(commit) => Work {
            pushed: Some(commit.clone()),
            done_notes: work.done_with_push(),
            has_new_words: false,
            files: work.files.pushed(),
            carried_out: Vec::new(),
            waited: Vec::new(),
            ..work
        },
        (Step::Open, Yield::Opened(pr)) => Work {
            pr: Some(pr.clone()),
            ..work
        },
        (Step::Review, Yield::Reviewed) => Work {
            reviewed: record.before.head.clone(),
            has_new_words: false,
            ..work
        },
        (Step::Try, Yield::Tried) => Work {
            tried: record.before.head.clone(),
            ..work
        },
        // The commit is the same, but what the reviewer has read isn't there any more.
        (Step::Describe, Yield::Nothing | Yield::Noted(_)) if work.has_new_words => Work {
            reviewed: None,
            has_new_words: false,
            ..work
        },
        (Step::Describe, Yield::NotDescribed(_)) => Work {
            has_new_words: false,
            ..work
        },
        (Step::MergeMain, Yield::MergedMain(Merged::Done { commit, tree })) => Work {
            head: Some(commit.clone()),
            files: with_commit(work.files, Some(tree)),
            ..work
        },
        (Step::Rerun { run, attempt }, Yield::Nothing) => Work {
            reruns: count_rerun(&work.reruns, run, attempt),
            ..work
        },
        (Step::AskCopilot, Yield::Nothing) => Work {
            copilot: work.copilot.was_there(record),
            ..work
        },
        (Step::AskCopilot, Yield::CopilotAsked) => Work {
            copilot: work.copilot.was_asked(record),
            ..work
        },
        (Step::AskCopilot, Yield::CopilotRefused { why, refusal }) => Work {
            copilot: work.copilot.was_refused(record, why, *refusal),
            ..work
        },
        // Whoever has written a story wants what is in it.
        (Step::Plan, Yield::NothingToTidy(_)) if work.is_tidy_up() => work,
        // Once it is pushed, people can see it, and they decide about it.
        (Step::Inspect, Yield::TooMuchTidied | Yield::NoTidyUp(_))
            if work.is_tidy_up() && work.pushed.is_none() =>
        {
            work
        }
        (Step::Agree | Step::Reply | Step::Build, Yield::Checks(left))
            if left.can_follow(record.step) =>
        {
            work
        }
        (Step::Prepare, Yield::Prepared { .. })
        | (Step::Readiness, Yield::Judged(_) | Yield::NotJudged(_))
        | (Step::Plan, Yield::Plan(_) | Yield::PlanWithChecks(_) | Yield::Outdated)
        | (Step::Fix, Yield::OnlyWords { .. })
        | (Step::Test, Yield::Tested { .. })
        | (Step::ReadFolder, Yield::Read(_))
        | (Step::Commit, Yield::Lacks { .. })
        | (Step::Inspect, Yield::Inspected(_))
        | (Step::MergeMain, Yield::MergedMain(_))
        | (Step::Try, Yield::NothingToTry)
        | (Step::Describe | Step::Retitle, Yield::Nothing | Yield::Noted(_)) => work,
        _ => return None,
    };
    Some(work)
}

/// All points that were rejected so far. Only one that the agent was told
/// about can be rejected, and only with a reason. One that it has fixed after all isn't
/// rejected any more.
fn rejected(work: &Work, record: &StepRecord, answers: &[Answer]) -> Vec<Rejection> {
    let told = &record.before.told;
    let is_told = |point: &Open| match point {
        // The place can have moved between the look of this step and the one before it.
        Open::Lost(file) => told
            .iter()
            .any(|told| matches!(told, Open::Lost(its) if its.name == file.name)),
        _ => told.contains(point),
    };
    let new = answers.iter().filter_map(|answer| match &answer.how {
        Settled::Rejected(reason) if !clean(reason).trim().is_empty() => Some(Rejection {
            point: answer.point.clone(),
            reason: reason.clone(),
        }),
        _ => None,
    });
    let new: Vec<Rejection> = new
        .filter(|new| new.point.can_be_rejected() && is_told(&new.point))
        .collect();
    let is_fixed = |point: &Open| {
        let mut answers = answers.iter();
        let fixed = answers.any(|one| one.point == *point && one.how == Settled::Fixed);
        fixed && is_told(point)
    };
    let is_kept =
        |old: &&Rejection| !is_fixed(&old.point) && !new.iter().any(|new| new.point == old.point);
    let old = work.rejected.iter().filter(is_kept).cloned();
    old.chain(new.clone()).collect()
}

fn count_rerun(all: &[Reruns], run: u64, attempt: u32) -> Vec<Reruns> {
    let before = all.iter().find(|reruns| reruns.run == run);
    let times = before.map_or(0, |reruns| reruns.times).saturating_add(1);
    let others = all.iter().filter(|reruns| reruns.run != run).copied();
    let new = Reruns {
        run,
        times,
        attempt,
    };
    others.chain([new]).collect()
}
