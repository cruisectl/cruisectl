//! How a step ended, or what a look at it showed, and where that leads.

use uuid::Uuid;

use super::files::{Seen, see_result, with_all_open};
use super::judge::is_rejected;
use super::learn::{count, learn};
use super::lost::without_lost;
use super::readiness::{question, without_check};
use super::rules::{RED_TESTS, TRIES, WaitKind};
use super::turn::{Turn, tried};
use super::waiting::forget;
use super::{
    Answer, Counts, Found, Hold, Merged, Need, Next, Open, Phase, Settled, Spent, Standstill, Step,
    StepEnd, StepRecord, TakeLess, Tidying, Why, Work, Yield,
};

const TOO_MUCH: &str = "the change is too large";
/// Short enough to be read as a whole in the question.
const WRONG_WORDS: &str = "the title or the description is wrong. Correct it on GitHub, or leave \
    the finding for a reason";

impl Turn<'_> {
    pub(super) fn ended(self, work: Work, id: Uuid, end: &StepEnd, spent: Spent) -> Next {
        let has_spoken = match end {
            StepEnd::Done(result) => *result != Yield::Outdated,
            StepEnd::GaveUp(_) => true,
            _ => false,
        };
        let work = with_program(count(work, id, Some(spent), has_spoken), id, true);
        let work = match end {
            StepEnd::Stopped => stopped(work),
            _ => without_doubt(work),
        };
        let Some(record) = open_step(&work, id) else {
            return Next::rest(work);
        };
        if is_left(&work, &record) {
            return self.left(work, &record, end);
        }
        let step = record.step;
        let work = work.with_answer(&record, end);
        let is_unpriced = step.needs_agent() && spent.micro_dollars.is_none();
        let work = match end {
            StepEnd::Unreachable | StepEnd::Stopped => work,
            // GitHub has answered, so the next outage is another one.
            _ if matches!(step, Step::Review | Step::Fix | Step::AskCopilot) => {
                over(work, WaitKind::Outage)
            }
            _ => work,
        };
        let closed = |work: Work| Work { step: None, ..work };
        match end {
            StepEnd::Done(result) => self
                .continue_unchanged(&work, &record, result, spent)
                .unwrap_or_else(|| self.done(work, &record, result)),
            // It stays open, because only a look can tell how far it came.
            StepEnd::Stopped => Next::rest(self.wait(work, Why::StepUnclear)),
            StepEnd::Failed { .. } | StepEnd::WrongForm { .. } | StepEnd::Stalled
                if record.is_stopped =>
            {
                Next::rest(self.wait(work, Why::StepUnclear))
            }
            StepEnd::Failed { why, again } | StepEnd::WrongForm { why, again } => {
                let why = why.clone();
                if *again && is_unpriced {
                    self.ask_for_price(work, step, why, false)
                } else {
                    self.failed(work, &record, Need::StepFailed { step, why }, *again)
                }
            }
            StepEnd::Stalled if is_unpriced => {
                self.ask_for_price(work, step, "the agent stalled".into(), false)
            }
            StepEnd::UsageLimit { .. } if is_unpriced => {
                self.ask_for_price(work, step, "the agent reached its usage limit".into(), true)
            }
            StepEnd::Stalled => self.failed(work, &record, Need::Stalled(step), true),
            StepEnd::Limit(kind) => {
                let kind = *kind;
                let need = without_check(step, Need::StepLimit { step, kind });
                self.ask(closed(work), need)
            }
            StepEnd::UsageLimit { until } => {
                let work = tried(work, &record);
                if work.counts.failed >= TRIES {
                    self.ask(work, Need::UsageLimit)
                } else if work.hold.is_some() {
                    Next::rest(work)
                } else {
                    self.wait_for_usage(work, *until)
                }
            }
            // Others can have its place among the agents meanwhile.
            StepEnd::Unreachable => self.wait_on(closed(work), Why::Unreachable),
            StepEnd::ConversationLost => self.lost_conversation(closed(work), step),
            StepEnd::Login(command) => {
                let need = match step {
                    step if step.is_by_reviewer() => Need::ReviewerLogin,
                    _ => Need::Login,
                };
                self.ask(closed(work), need(command.clone()))
            }
            StepEnd::GaveUp(words) => {
                let need = without_check(step, Need::GaveUp(words.clone()));
                self.ask(closed(work), need)
            }
        }
    }

    pub(super) fn found(self, work: Work, id: Uuid, found: &Found, spent: Option<Spent>) -> Next {
        let Some(record) = open_step(&work, id) else {
            return Next::rest(work);
        };
        if *found == Found::ReadyPr {
            let is_ready = true;
            return self.found(Work { is_ready, ..work }, id, &Found::NotDone, spent);
        }
        // While nobody knows how it ended, the time isn't known either.
        let spent = match found {
            Found::Unclear | Found::Failed { .. } => spent,
            _ => Some(spent.unwrap_or_else(|| self.guess(&record))),
        };
        let is_done = matches!(found, Found::Done(_));
        let work = count(work, id, spent, is_done);
        let work = match found {
            Found::Unclear | Found::Failed { .. } => with_program(work, id, false),
            Found::ForeignCommit => without_doubt(work).with_foreign_commit(),
            _ => without_doubt(work),
        };
        let step = record.step;
        let closed = |work: Work| Work {
            step: None,
            wait: None,
            ..work
        };
        match found {
            // GitHub never says that a request isn't there. If the work comes back to this
            // commit, it looks for it once more.
            Found::Unclear | Found::Failed { .. }
                if step == Step::AskCopilot && is_left(&work, &record) =>
            {
                self.proceed(closed(work))
            }
            Found::Unclear => self.wait_on(work, Why::StepUnclear),
            Found::Failed { .. } if work.phase.is_over() => Next::rest(closed(work)),
            // The step stays open, because it may have been done before.
            Found::Failed { why, again } => {
                let next = if *again {
                    self.wait_on(work.clone(), Why::StepUnclear)
                } else {
                    let wait = None;
                    Next::rest(Work {
                        wait,
                        ..work.clone()
                    })
                };
                if *again && next.work.hold == work.hold {
                    return next;
                }
                let why = why.clone();
                self.ask(next.work, Need::StepFailed { step, why })
            }
            Found::Done(result) if is_left(&work, &record) => {
                self.left(work, &record, &StepEnd::Done(result.clone()))
            }
            _ if is_left(&work, &record) => self.proceed(closed(work)),
            Found::Done(result) => self.done(work, &record, result),
            Found::NotDone | Found::ReadyPr if record.attempt > 0 => {
                let unknown = || "it didn't come to an end".into();
                let why = record.why.clone().unwrap_or_else(unknown);
                self.retry(work, &record, Need::StepFailed { step, why })
            }
            Found::NotDone | Found::ReadyPr if work.hold.is_some() => Next::rest(closed(work)),
            Found::NotDone | Found::ReadyPr => self.begin(work, step),
            Found::ForeignCommit => self.ask(closed(work), Need::ForeignCommit),
            Found::ClosedPr(pr) => self.ask(closed(work), Need::PrClosed(pr.clone())),
        }
    }

    /// The end of a step that the work doesn't need any more. What it did still
    /// counts.
    fn left(self, work: Work, record: &StepRecord, end: &StepEnd) -> Next {
        let may_have_worked = match end {
            StepEnd::Stopped => true,
            StepEnd::Failed { .. } | StepEnd::Stalled => record.step.looks_first(),
            _ => false,
        };
        if may_have_worked && !work.phase.is_over() {
            return Next::rest(self.wait(work, Why::StepUnclear));
        }
        let known = match end {
            StepEnd::Done(result) => learn(work.clone(), record, result),
            _ => None,
        };
        let conflict = match end {
            StepEnd::Done(Yield::MergedMain(Merged::Conflict { files, .. })) => {
                Some(Open::Conflict(files.clone()))
            }
            _ => None,
        };
        let work = known.unwrap_or(work);
        let files = match end {
            StepEnd::Done(Yield::MergedMain(Merged::Done { tree, .. })) => {
                work.files.clone().with_late(tree)
            }
            _ => work.files.clone(),
        };
        self.proceed(Work {
            files,
            step: None,
            wait: None,
            open: conflict.into_iter().chain(work.open.clone()).collect(),
            ..work
        })
    }

    /// The limit can't count such a run, so each new one could spend all that is left.
    fn ask_for_price(self, work: Work, step: Step, why: String, is_limited: bool) -> Next {
        let work = Work {
            step: None,
            wait: None,
            ..work
        };
        let need = Need::PriceUnknown {
            step,
            why,
            is_limited,
        };
        self.ask(work, without_check(step, need))
    }

    fn failed(self, work: Work, record: &StepRecord, need: Need, again: bool) -> Next {
        if !again {
            let need = if record.step.settles_checks() {
                without_check(record.step, need)
            } else {
                need
            };
            self.ask(Work { step: None, ..work }, need)
        } else if record.step.looks_first() {
            // It may have arrived all the same, and GitHub may need a moment.
            let why = match need {
                Need::StepFailed { why, .. } => Some(why),
                _ => None,
            };
            let step = Some(StepRecord {
                why,
                ..record.clone()
            });
            Next::rest(self.wait(Work { step, ..work }, Why::StepUnclear))
        } else {
            self.retry(work, record, need)
        }
    }

    fn lost_conversation(self, work: Work, step: Step) -> Next {
        let work = Work {
            conversation: None,
            continue_unchanged: None,
            ..work
        };
        if work.hold.is_some() {
            return Next::rest(work);
        }
        let why = "the previous agent conversation is gone".into();
        self.ask(work, Need::StepFailed { step, why })
    }

    fn continue_unchanged(
        self,
        work: &Work,
        record: &StepRecord,
        result: &Yield,
        spent: Spent,
    ) -> Option<Next> {
        let Yield::Files {
            tree,
            answers,
            not_told,
            ..
        } = result
        else {
            return None;
        };
        let step = record.step;
        if !matches!(step, Step::Build | Step::Fix)
            || spent == Spent::NO_AGENT
            || record.is_stopped
            || record.before.tree.as_ref() != Some(tree)
            || !work
                .conversation
                .is_some_and(|conversation| conversation.is_started)
            || answers
                .iter()
                .any(|answer| matches!(answer.how, Settled::Rejected(_)))
        {
            return None;
        }
        let told = &record.before.told;
        let was_told_nothing =
            !told.is_empty() && told.iter().all(|point| not_told.contains(point));
        let is_finishing_files = work.files.is_uncommitted()
            && (record.attempt > 1 || !work.begun.is_empty())
            || finishes_existing_repair(work, record, result);
        let needs_build = !work.open.is_empty()
            || work.counts.is_red
            || work.pushed.is_none() && !work.files.is_uncommitted();
        if is_finishing_files
            || step == Step::Fix && was_told_nothing
            || work.tidying.less == TakeLess::Due
            || step == Step::Build && !needs_build
            || work.open.iter().any(|point| matches!(point, Open::Lost(_)))
        {
            return None;
        }
        let (work, _) = see_result(work.clone(), result);
        let counts = Counts {
            failed: 0,
            ..work.counts
        };
        let work = Work {
            step: None,
            counts,
            ..work
        };
        if record.before.automatic_continuation {
            return Some(if work.counts.is_red && work.open.is_empty() {
                self.ask(self.enter(work, Phase::Doing(Step::Test)), Need::TestsRed)
            } else if step == Step::Build && work.open.is_empty() {
                self.ask(work, Need::NoChange)
            } else {
                let later: Vec<_> = work
                    .open
                    .iter()
                    .filter(|point| !record.before.told.contains(point) || not_told.contains(point))
                    .cloned()
                    .collect();
                self.stands_still(
                    self.enter(work, Phase::Doing(Step::Test)),
                    Standstill::NothingChanged,
                    &later,
                )
            });
        }
        Some(self.go_to(
            Work {
                continue_unchanged: Some(step),
                ..work
            },
            step,
        ))
    }

    fn done(self, work: Work, record: &StepRecord, result: &Yield) -> Next {
        let step = record.step;
        let Some(known) = learn(work.clone(), record, result) else {
            return self.ask(work, Need::StepUnclear(step));
        };
        let told = &record.before.told;
        let not_told = match result {
            Yield::Files { not_told, .. } => &not_told[..],
            _ => &[],
        };
        let is_later = |open: &&Open| !told.contains(open) || not_told.contains(open);
        let later: Vec<Open> = work.open.iter().filter(is_later).cloned().collect();
        let (known, seen) = see_result(known, result);
        let known = match result {
            Yield::Files { answers, .. } => {
                let is_told = |open: &&Open| !not_told.contains(open);
                let heard: Vec<Open> = told.iter().filter(is_told).cloned().collect();
                known.with_refused_notes(&heard, answers)
            }
            _ => known,
        };
        let has_refused = known.refused_notes.len() > work.refused_notes.len();
        let is_finished = finishes_existing_repair(&work, record, result);
        let counts = Counts {
            // Between two tries of a step, a look at the folder is no success.
            failed: if step == Step::ReadFolder {
                known.counts.failed
            } else {
                0
            },
            ..known.counts
        };
        let work = Work {
            step: None,
            wait: None,
            counts,
            ..known
        };
        let was_told_nothing = !told.is_empty() && told.iter().all(|open| not_told.contains(open));
        // Those of the newest commit are never too old.
        let is_old = matches!(seen, Seen::Old | Seen::MaybeOld) && work.files.is_uncommitted();
        match (step, result) {
            // Nobody expects a change: there was no agent, or it only had to put the files in
            // order that a try before has left.
            (Step::Fix, _) if (was_told_nothing || is_finished) && !is_old => {
                self.go_to(work, Step::Test)
            }
            (_, Yield::OnlyWords { points, says, .. }) => {
                self.ask_for_words(work, points, says.as_deref())
            }
            (_, Yield::Reworded { answers, .. }) => self.reworded(work, answers),
            (_, Yield::Checks(left)) => self.after_checks(work, left),
            (Step::Build | Step::Fix, _) => self.built(work, seen, &later, has_refused),
            _ if seen == Seen::Old => self.stands_still(work, Standstill::OldTree, &later),
            _ if seen == Seen::MaybeOld => {
                self.stands_still(work, Standstill::MaybeOldTree, &later)
            }
            (Step::ReadFolder, _) => self.after_look(work),
            (_, Yield::Tested { passed, .. }) => self.tested(work, *passed),
            (_, Yield::Commit(new)) => self.committed(without_lost(work), new.is_some()),
            (_, Yield::CommitWithout { .. }) => self.committed(without_lost(work), true),
            (_, Yield::Lacks { files, main }) => self.lacks(work, files, main),
            (_, Yield::TooMuchTidied) if work.takes_less() => {
                let tidying = Tidying {
                    less: TakeLess::Due,
                    ..work.tidying
                };
                self.go_to(Work { tidying, ..work }, Step::Build)
            }
            (_, Yield::TooMuchTidied) => self.ask(work, Need::NoTidyUp(TOO_MUCH.into())),
            (_, Yield::NoTidyUp(why)) => self.ask(work, Need::NoTidyUp(why.clone())),
            (_, Yield::Inspected(ids)) if !ids.is_empty() => {
                let work = self.enter(work, Phase::Doing(Step::Push));
                self.hold(work, Hold::Weakened(ids.clone()))
            }
            (_, Yield::MergedMain(merged)) => self.merged(without_lost(work), merged),
            (Step::Push, _) if work.pr.is_none() => self.go_to(work, Step::Open),
            (Step::Folder, _) => self.go_to(work, Step::Prepare),
            (Step::Prepare, _) | (_, Yield::Outdated) => self.go_to(work, Step::Readiness),
            (_, Yield::Judged(answer)) => match question(answer) {
                Some(need) => self.ask(work, need),
                None => self.go_to(work, Step::Plan),
            },
            (_, Yield::NotJudged(why)) => self.ask(work, Need::NotChecked(why.clone())),
            // The user has said something meanwhile that the agent didn't know.
            (_, Yield::NothingToTidy(_)) if !later.is_empty() => self.go_to(work, Step::Plan),
            (_, Yield::NothingToTidy(_)) if work.asks_nobody() => self.finish(work, Phase::Dropped),
            (_, Yield::NothingToTidy(why)) => self.ask(work, Need::GaveUp(why.clone())),
            (_, Yield::PlanWithChecks(_)) => self.go_to(work, Step::Agree),
            (Step::Plan, _) => self.go_to(work, Step::Build),
            (Step::Inspect, _) => self.go_to(work, Step::Push),
            (Step::Push | Step::Open, _) => self.go_to(work, Step::AskCopilot),
            (Step::AskCopilot, _) => self.after_copilot(work),
            (Step::Review, _) => self.reviewed(work),
            (Step::Try, _) => self.tried_app(work, result),
            _ => self.check(work),
        }
    }

    /// The next thing to do is a look at GitHub and not a fix, since there is nothing to fix
    /// here. See [`Work::asks_for_words`].
    fn ask_for_words(self, work: Work, points: &[Open], says: Option<&str>) -> Next {
        let orders = work.open.iter().filter(|open| open.order().is_some());
        let open = orders.chain(points).cloned().collect();
        let work = self.enter(Work { open, ..work }, Phase::Checking);
        let why = match says {
            Some(says) => format!("{WRONG_WORDS}. The agent says: {says}"),
            None => WRONG_WORDS.into(),
        };
        let step = Step::Fix;
        self.ask(work, Need::StepFailed { step, why })
    }

    /// Sends the new words. The commit is the same, so only another review can tell whether they
    /// are right now, or whether the agent has rejected a finding with good reason. Words that
    /// never arrive aren't worth one.
    fn reworded(self, work: Work, answers: &[Answer]) -> Next {
        let is_rejected = |one: &Answer| matches!(one.how, Settled::Rejected(_));
        let has_reasons = answers.iter().any(is_rejected);
        let orders = work.open.iter().filter(|open| open.order().is_some());
        let open = orders.cloned().collect();
        let work = Work {
            open,
            reviewed: work.reviewed.filter(|_| !has_reasons),
            has_new_words: !has_reasons,
            ..work
        };
        self.go_to(work, Step::Describe)
    }

    fn reviewed(self, work: Work) -> Next {
        let counts = Counts {
            reviews: work.counts.reviews.saturating_add(1),
            ..work.counts
        };
        let work = Work { counts, ..work };
        if work.reviewed == work.pushed {
            self.go_to(work, Step::Describe)
        } else {
            // It read something else, and would do so again.
            self.ask(work, Need::StepUnclear(Step::Review))
        }
    }

    /// The end of an agent that may change files. `later` are the points that
    /// it wasn't told about. `has_refused` if it has just refused a note.
    fn built(self, work: Work, seen: Seen, later: &[Open], has_refused: bool) -> Next {
        let told = work.open.iter().filter(|open| !later.contains(open));
        let is_done = |open: &Open| (open.order()).is_some_and(|order| work.begun.contains(&order));
        let (done, left): (Vec<Open>, Vec<Open>) = told.cloned().partition(is_done);
        let sign = Self::standstill(&work, seen, &left);
        let has_refused = has_refused && left.is_empty();
        let is_answered =
            sign == Some(Standstill::NothingChanged) && (has_refused || has_reasons(&work, &left));
        // An order that isn't done never goes without a word.
        let is_kept = |open: &Open| open.order().is_some() || sign.is_some() && !is_answered;
        let kept = left.into_iter().filter(is_kept);
        let work = Work {
            open: kept.chain(later.iter().cloned()).collect(),
            carried_out: work.carried_out.into_iter().chain(done).collect(),
            ..work
        };
        match sign {
            Some(sign) if !is_answered => {
                // If the user says so, what is there goes its way.
                let work = self.enter(work, Phase::Doing(Step::Test));
                self.stands_still(work, sign, later)
            }
            _ => self.go_to(work, Step::Test),
        }
    }

    /// Asks about the points that are open now, but not about the later ones.
    fn stands_still(self, work: Work, sign: Standstill, later: &[Open]) -> Next {
        let is_named = |open: &&Open| !later.contains(open);
        let open = work.open.iter().filter(is_named).cloned().collect();
        self.ask(work, Need::NoProgress { sign, open })
    }

    fn tested(self, work: Work, passed: bool) -> Next {
        let red = if passed {
            0
        } else {
            work.counts.red.saturating_add(1)
        };
        let is_merged = work.counts.is_merged && !passed;
        let counts = Counts {
            red,
            is_red: !passed,
            is_merged,
            ..work.counts
        };
        let work = Work { counts, ..work };
        if passed {
            self.go_to(work, Step::Commit)
        } else if red >= RED_TESTS {
            self.ask(work, Need::TestsRed)
        } else if is_merged {
            // An agent has to repair what the merge broke, as after a conflict.
            self.start_round(work)
        } else {
            self.repair(work)
        }
    }

    fn committed(self, work: Work, is_new: bool) -> Next {
        let is_ours = work.head.is_some() && work.head != work.base;
        if is_new || is_ours && work.head != work.pushed {
            return self.go_to(work, Step::Inspect);
        }
        // Nothing here is new, so no order has been carried out after all.
        let work = with_all_open(work);
        if work.pushed.is_none() {
            self.ask(self.enter(work, Phase::Doing(Step::Build)), Need::NoChange)
        } else if work.pr.is_none() {
            self.go_to(work, Step::Open)
        } else {
            self.check(work)
        }
    }

    fn merged(self, work: Work, merged: &Merged) -> Next {
        let has_orders = work.open.iter().any(|open| open.order().is_some());
        // GitHub only says that there is a conflict. Git has looked now.
        let is_other = |open: &&Open| !matches!(open, Open::Conflict(_));
        let others: Vec<Open> = work.open.iter().filter(is_other).cloned().collect();
        match merged {
            // Once it is pushed, the team can have the work again, without what the user
            // wants.
            Merged::Done { .. } if has_orders => self.start_round(Work {
                open: others,
                ..work
            }),
            Merged::Nothing if has_orders => self.start_round(work),
            Merged::Nothing if work.head == work.pushed => {
                let work = self.enter(work, Phase::Checking);
                self.ask(work, Need::ConflictUnclear)
            }
            Merged::Nothing | Merged::Done { .. } => {
                let counts = Counts {
                    is_merged: true,
                    ..work.counts
                };
                self.go_to(Work { counts, ..work }, Step::Test)
            }
            Merged::Conflict { files, .. } => {
                let conflict = Open::Conflict(files.clone());
                let open = [vec![conflict], others].concat();
                self.start_round(Work { open, ..work })
            }
        }
    }
}

/// Remembers whether the program of the step has ended.
fn with_program(work: Work, id: Uuid, is_gone: bool) -> Work {
    let of_step = |record: StepRecord| StepRecord {
        is_gone: if record.id == id {
            is_gone
        } else {
            record.is_gone
        },
        ..record
    };
    let step = work.step.map(of_step);
    Work { step, ..work }
}

/// Whoever stopped it, it isn't the step that failed.
fn stopped(work: Work) -> Work {
    let step = work.step.map(|record| StepRecord {
        is_stopped: true,
        ..record
    });
    Work { step, ..work }
}

/// It is clear now how the step ended, so the next doubt has all its time.
fn without_doubt(work: Work) -> Work {
    over(work, WaitKind::Step)
}

fn over(work: Work, kind: WaitKind) -> Work {
    let waited = forget(work.waited, kind);
    Work { waited, ..work }
}

/// Whether the agent was given points that it can reject, and rejected every one.
/// The repair has already written these files. Its answer settles the points
/// that were still open when the previous try stopped.
fn finishes_existing_repair(work: &Work, record: &StepRecord, result: &Yield) -> bool {
    let Yield::Files {
        tree,
        answers,
        not_told,
        ..
    } = result
    else {
        return false;
    };
    let told = &record.before.told;
    record.step == Step::Fix
        && work.files.is_uncommitted()
        && !work.counts.is_red
        && record.before.tree.as_ref() == Some(tree)
        && !told.is_empty()
        && told.iter().all(|point| {
            point.order().is_none()
                && (not_told.contains(point)
                    || answers
                        .iter()
                        .any(|answer| answer.point == *point && answer.how == Settled::Fixed))
        })
}

fn has_reasons(work: &Work, told: &[Open]) -> bool {
    let mut points = told.iter().filter(|open| open.can_be_rejected()).peekable();
    points.peek().is_some() && points.all(|point| is_rejected(work, point))
}

fn open_step(work: &Work, id: Uuid) -> Option<StepRecord> {
    work.step.clone().filter(|record| record.id == id)
}

/// While the user has the folder, nothing that a step says about it counts.
fn is_left(work: &Work, record: &StepRecord) -> bool {
    let is_next = work.phase == Phase::Doing(record.step) || record.step == Step::ReadFolder;
    record.is_left || !is_next || work.hold == Some(Hold::TakenOver)
}
