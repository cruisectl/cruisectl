//! What the user wants from a work.

use super::agree;
use super::copilot::is_about_copilot;
use super::files::see_theirs;
use super::finishing::needs_a_word;
use super::lost::without_old_yes;
use super::next::after_that;
use super::readiness;
use super::rules::LOST_TRIES;
use super::turn::Turn;
use super::{
    Copilot, Counts, GivenBack, Hold, Need, Next, Open, Order, OrderId, Phase, Rejection,
    Standstill, Step, StepRecord, Tidying, WeakId, Why, Wish, Work,
};
use crate::clean::clean;

impl Turn<'_> {
    /// Whoever wants something of a tidy-up has a say in it, but only if it changes something.
    pub(super) fn user(self, work: Work, wish: &Wish) -> Next {
        let heard = work.clone().with_say(wish);
        let nothing = Next::rest(heard.clone());
        let next = self.wished(heard, wish);
        if next == nothing {
            Next::rest(work)
        } else {
            next
        }
    }

    fn wished(self, work: Work, wish: &Wish) -> Next {
        match wish {
            // Without knowing where it belongs, nothing may begin.
            _ if !work.has_place() && !matches!(wish, Wish::Pause | Wish::Drop) => Next::rest(work),
            Wish::Pause => self.pause(work),
            Wish::Go => self.go_on(work),
            Wish::GoAs { seen, .. } if work.may_change_login(*seen) => self.go_on(work),
            Wish::CheckAgain => self.check_again(work),
            Wish::SetCheck {
                criterion,
                way,
                criteria,
            } => self.set_check(work, criterion, way, criteria),
            Wish::TakeOver => self.take_over(work),
            Wish::HandBack(back) => self.take_back(work, back),
            Wish::Accept(ids) => self.accept(work, ids),
            Wish::Undo => self.undo(work),
            Wish::Decide {
                point: Open::Noted { id, .. },
                is_wanted,
            } => self.decide_note(work, *id, *is_wanted),
            Wish::Decide { point, is_wanted } => self.decide(work, point, *is_wanted),
            Wish::LeaveRest(points) => self.leave_rest(work, points),
            Wish::DecideLoss { file, agreed } => self.decide_loss(work, file, agreed.as_ref()),
            Wish::AskCopilot => self.ask_copilot(work),
            Wish::WithoutCopilot => self.without_copilot(work),
            Wish::SendBack(text) => self.send_back(work, text),
            Wish::SendNotes { text, notes } => self.send_notes(work, text, notes),
            Wish::Pick(comment) => self.pick(work, comment),
            Wish::Sent(told) => self.sent(work, told),
            Wish::StandStill => Self::stand_still(work),
            Wish::NotSent if work.is_sending => self.not_sent(work),
            Wish::MaybeSent if work.is_sending => self.maybe_sent(work),
            Wish::GoAs { .. } | Wish::NotSent | Wish::MaybeSent => Next::rest(work),
            Wish::Split(of) => self.split(work, *of),
            Wish::Drop => self.finish(work, Phase::Dropped),
        }
    }

    fn check_again(self, work: Work) -> Next {
        let step = readiness::is_asked(&work).then_some(Step::Readiness);
        match step.or_else(|| agree::unsettled(&work)) {
            Some(step) => self.go_to(start_afresh(work), step),
            None => Next::rest(work),
        }
    }

    fn pause(self, work: Work) -> Next {
        if work.hold.is_some() {
            return Next::rest(work);
        }
        self.stop(work, Hold::Paused)
    }

    fn take_over(self, work: Work) -> Next {
        if work.base.is_none() || work.hold == Some(Hold::TakenOver) {
            return Next::rest(work);
        }
        let files = work.files.clone().taken();
        let work = Work {
            files,
            was_taken: true,
            ..work
        };
        self.stop(work, Hold::TakenOver)
    }

    fn stop(self, work: Work, hold: Hold) -> Next {
        let order = work.step.is_some().then_some(Order::Stop);
        let step = work.step.clone().map(|record| StepRecord {
            is_stopped: true,
            ..record
        });
        let next = self.hold(Work { step, ..work }, hold);
        Next { order, ..next }
    }

    /// Everything is looked at again, whatever was there before: the user may
    /// have changed anything. A step that hasn't ended yet comes first.
    fn take_back(self, work: Work, back: &GivenBack) -> Next {
        if work.hold != Some(Hold::TakenOver) {
            return Next::rest(work);
        }
        let next = match work.phase {
            // Without the setup, neither an agent nor the tests may begin there. And since no
            // agent has done anything yet, the story is still to be built.
            Phase::Doing(Step::Prepare) => Step::Prepare,
            // A part of it couldn't be read, but its folder is there.
            Phase::Doing(Step::Folder) if work.base.is_some() => Step::Prepare,
            _ => Step::Test,
        };
        let (work, doubt) = see_theirs(start_afresh(work), back);
        let counts = Counts {
            is_merged: false,
            ..work.counts
        };
        // Of an order, nobody knows whether the user has carried it out.
        let is_order = |open: &&Open| open.order().is_some();
        let work = Work {
            open: work.open.iter().filter(is_order).cloned().collect(),
            // What an agent had begun may be gone now.
            begun: Vec::new(),
            past: Vec::new(),
            is_finishing: false,
            counts,
            ..work
        };
        let work = match doubt {
            // The user may not know that a step has taken their change away.
            Some(sign) => {
                let open = Vec::new();
                self.ask(work, Need::NoProgress { sign, open }).work
            }
            None => work,
        };
        self.go_to(work, next)
    }

    fn accept(self, work: Work, ids: &[WeakId]) -> Next {
        let Some(Hold::Weakened(weak)) = &work.hold else {
            return Next::rest(work);
        };
        let left: Vec<WeakId> = weak
            .iter()
            .filter(|id| !ids.contains(id))
            .cloned()
            .collect();
        if left.is_empty() {
            self.resume(Work { hold: None, ..work })
        } else {
            let hold = Some(Hold::Weakened(left));
            Next::rest(Work { hold, ..work })
        }
    }

    /// Only what the user wants fixed stops being rejected. For the rest, the reason of the
    /// agent still has to reach its comment on GitHub.
    fn decide(self, work: Work, point: &Open, is_wanted: bool) -> Next {
        let is_kept = |old: &Rejection| !is_wanted || old.point != *point;
        let rejected = work.rejected.iter().filter(|old| is_kept(old));
        let work = Work {
            rejected: rejected.cloned().collect(),
            ..work
        };
        match (&work.hold, work.phase) {
            (Some(Hold::Needs(Need::Disputed(open))), _) => {
                let left = open.iter().filter(|other| *other != point);
                let left: Vec<Open> = left.cloned().collect();
                if left.is_empty() {
                    self.look_anew(new_rounds(start_afresh(work)))
                } else {
                    let hold = Some(Hold::Needs(Need::Disputed(left)));
                    Next::rest(Work { hold, ..work })
                }
            }
            (Some(_), _) if !is_wanted && work.asks_for_words() => {
                let left = work.open.iter().filter(|other| *other != point);
                let open: Vec<Open> = left.cloned().collect();
                let work = Work { open, ..work };
                let is_settled = work.wrong_words().is_empty();
                if is_settled {
                    self.look_anew(new_rounds(start_afresh(work)))
                } else {
                    Next::rest(work)
                }
            }
            (None, Phase::Checking | Phase::Clean) => {
                let described = None;
                self.look_anew(Work { described, ..work })
            }
            _ => Next::rest(work),
        }
    }

    /// It gets no more rounds: whatever else is open is asked about again.
    fn leave_rest(self, work: Work, points: &[Open]) -> Next {
        let hold = work.hold.clone();
        let asked = hold.as_ref().map(Hold::findings_to_leave);
        let Some(Hold::Needs(need)) = hold.filter(|_| asked.is_some_and(|asked| asked == points))
        else {
            return Next::rest(work);
        };
        if points.is_empty() {
            return Next::rest(work);
        }
        let is_left = |open: &&Open| !points.contains(open);
        let open = work.open.iter().filter(is_left).cloned().collect();
        let work = start_afresh(Work { open, ..work });
        match need {
            Need::NoProgress { sign, .. } if sign != Standstill::SameFailure => {
                self.answer(work, &need)
            }
            _ => self.look_anew(work),
        }
    }

    /// An answer from a window that still shows the time before doesn't count any more.
    pub(super) fn look_anew(self, work: Work) -> Next {
        let since = after_that(work.since, self.now);
        let next = self.check(work);
        Next {
            work: Work { since, ..next.work },
            ..next
        }
    }

    fn undo(self, work: Work) -> Next {
        let Some(Hold::Weakened(weak)) = &work.hold else {
            return Next::rest(work);
        };
        let work = weak.iter().cloned().fold(work.clone(), |work, check| {
            with_order(work, |id| Open::Undo { id, check })
        });
        self.repair(start_afresh(work))
    }

    fn send_back(self, work: Work, text: &str) -> Next {
        if !work.takes_orders() || clean(text).trim().is_empty() {
            return Next::rest(work);
        }
        let text = text.to_owned();
        if let Some(step) = work.refused_step() {
            return self.guide(work, step, text);
        }
        self.begin_with(work, |work| with_order(work, |id| Open::Wish { id, text }))
    }

    /// An agent begins with the orders that `add` gives the work, and with all that is open.
    pub(super) fn begin_with(self, work: Work, add: impl FnOnce(Work) -> Work) -> Next {
        // Whoever sends it back from there knows that people read it.
        let is_finishing = work.is_finishing
            || work.phase == Phase::WithTeam
            || matches!(&work.hold, Some(Hold::Needs(Need::NotFinished { .. })));
        let is_answer = readiness::is_asked(&work);
        let without_checks = work.hold == Some(Hold::Needs(Need::ChecksUnread));
        let work = add(without_old_yes(work));
        let open = work.open.clone();
        let work = start_afresh(work);
        let work = Work {
            is_finishing,
            round: 0,
            past: Vec::new(),
            // It may look once more at what the merge lacks.
            open,
            counts: Counts {
                lost: 0,
                ..work.counts
            },
            ..work
        };
        match work.step.clone() {
            // First it has to be clear what this step did, unless something else comes in its
            // place anyway.
            Some(record)
                if !record.is_left
                    && work.phase == Phase::Doing(record.step)
                    && !is_replaced(&work, record.step) =>
            {
                // The fix that goes on is the first of the new rounds.
                let round = u8::from(record.step == Step::Fix);
                Self::look(Work { round, ..work }, record)
            }
            _ if is_answer => self.go_to(work, Step::Plan),
            // Another plan would only lead to the same question.
            _ if without_checks => self.go_to(work, Step::Build),
            _ if work.pushed.is_some() => self.carry_out_orders(work),
            _ => self.repair(work),
        }
    }

    /// A round for what the user wants. A conflict that GitHub sees has to be in the folder
    /// first, or no agent can solve it.
    pub(super) fn carry_out_orders(self, work: Work) -> Next {
        let is_unmerged = |open: &Open| matches!(open, Open::Conflict(files) if files.is_empty());
        if !work.open.iter().any(is_unmerged) {
            return self.start_round(work);
        }
        let counts = Counts {
            merges: work.counts.merges.saturating_add(1),
            ..work.counts
        };
        self.go_to(Work { counts, ..work }, Step::MergeMain)
    }

    /// Begins anew with the requests to Copilot. It still looks first, so a review that GitHub
    /// shows by now is taken.
    fn ask_copilot(self, work: Work) -> Next {
        let is_with_others = work.phase == Phase::WithTeam || work.hold == Some(Hold::TakenOver);
        if !self.rules.copilot || is_with_others {
            return Next::rest(work);
        }
        let is_asked = work.asks_about_copilot();
        let has_none = work.pushed.as_ref();
        let has_none = has_none.is_some_and(|head| work.copilot.is_missing(head));
        let rests = matches!(work.phase, Phase::Checking | Phase::Clean) && work.hold.is_none();
        let copilot = Copilot::wanted(work.pushed.as_ref());
        if is_asked || rests && has_none {
            let step = None;
            let work = start_afresh(Work { copilot, ..work });
            self.go_to(Work { step, ..work }, Step::AskCopilot)
        } else if has_none || work.copilot.is_off() {
            Next::rest(Work { copilot, ..work })
        } else {
            Next::rest(work)
        }
    }

    /// Our own review counts then. What was sent already can still bring a review, and its
    /// comments count.
    fn without_copilot(self, work: Work) -> Next {
        if work.phase == Phase::WithTeam || work.copilot.is_off_by_user() {
            return Next::rest(work);
        }
        let is_asked = work.asks_about_copilot();
        let is_in_step = work.phase == Phase::Doing(Step::AskCopilot);
        let is_waiting = work.wait.is_some_and(|wait| wait.why == Why::CopilotReview);
        let head = work.pushed.clone();
        let is_missing = is_asked || is_in_step || is_waiting;
        let copilot = work.copilot.clone();
        let copilot = copilot.off_by_user(head.as_ref(), is_missing);
        let work = Work { copilot, ..work };
        let work = if is_asked { start_afresh(work) } else { work };
        if is_in_step {
            // Whatever it still does, nothing depends on it.
            let (step, wait) = (None, None);
            self.after_copilot(Work { step, wait, ..work })
        } else if is_missing {
            self.check(work)
        } else {
            Next::rest(work)
        }
    }

    fn go_on(self, work: Work) -> Next {
        let Some(hold) = work.hold.clone() else {
            return Next::rest(work);
        };
        match hold {
            // These need more than a yes.
            Hold::TakenOver
            | Hold::Weakened(_)
            | Hold::Needs(Need::Disputed(_) | Need::NotesRefused(_)) => Next::rest(work),
            Hold::AskPush if needs_a_word(&work) => self.ask_to_finish(work),
            Hold::AskPush => self.go_at_once(start_afresh(work), Step::Push),
            Hold::Paused => self.resume(Work {
                hold: None,
                ..without_continuation(work)
            }),
            // The commit is the same, so only another review can tell whether the words are
            // right now.
            Hold::Needs(_) if work.asks_for_words() => self.check(Work {
                reviewed: None,
                ..new_rounds(start_afresh(work))
            }),
            Hold::Needs(Need::LinesLost { files, .. }) => self.go_on_with_losses(work, &files),
            Hold::Needs(need) => self.answer(start_afresh(work), &need),
        }
    }

    /// "Go on" allows once more what the question was about.
    fn answer(self, work: Work, need: &Need) -> Next {
        match need {
            Need::NotReady(_) | Need::NotChecked(_) => self.go_to(work, Step::Plan),
            // The build doesn't begin before the user has seen what is open.
            Need::ChecksOpen(_) | Need::ChecksNotSettled { .. } | Need::ChecksUnread => {
                self.go_to(work, Step::Build)
            }
            Need::WorkLimit(_) => {
                let counts = Counts {
                    more: work.counts.more.saturating_add(1),
                    ..work.counts
                };
                self.resume(Work { counts, ..work })
            }
            Need::TokensUsed { .. } => {
                let counts = Counts {
                    tokens_before: work.spent.unpriced(),
                    ..work.counts
                };
                self.resume(Work { counts, ..work })
            }
            Need::RerunsUsed { run } => {
                let others = work.reruns.iter().filter(|reruns| reruns.run != *run);
                let reruns = others.copied().collect();
                self.resume(Work { reruns, ..work })
            }
            Need::NoTidyUp(_) => {
                let tidying = Tidying {
                    is_wanted: true,
                    ..work.tidying
                };
                self.resume(Work { tidying, ..work })
            }
            // The user may have allowed or installed what they lack. An agent would get the
            // old result, for money.
            Need::TestsRed => self.go_to(work, Step::Test),
            Need::GaveUp(_) if work.counts.is_red => self.go_to(work, Step::Test),
            Need::NotFinished { .. } => self.finish_the_rest(work),
            // The points may be old by now, so GitHub is read again first.
            Need::RoundsUsed(_) => self.check(new_rounds(work)),
            Need::NoProgress {
                sign: Standstill::SameFailure,
                ..
            } => self.start_round(new_rounds(work)),
            // What the question named is settled. If GitHub still sees a point,
            // it comes back with the next facts.
            Need::NoProgress { open: named, .. } => {
                let is_left = |open: &&Open| !named.contains(open);
                let open = work.open.iter().filter(is_left).cloned().collect();
                let work = Work { open, ..work };
                // A fix that was cut short is still the same one.
                self.resume(match work.phase {
                    Phase::Doing(Step::Test) => new_rounds(work),
                    _ => work,
                })
            }
            // The review got lost, so there has to be another one.
            Need::WaitedTooLong(Why::OwnReview) => self.check(Work {
                reviewed: None,
                ..work
            }),
            _ => self.resume(work),
        }
    }

    /// Goes on where it was. Of a step that has begun, nobody knows how far it
    /// came.
    pub(super) fn resume(self, work: Work) -> Next {
        match (work.phase, work.step.clone()) {
            (Phase::Doing(step), Some(record)) if record.step == step && !record.is_left => {
                Self::look(Work { wait: None, ..work }, record)
            }
            _ => self.proceed(work),
        }
    }
}

/// Whether an order of the user comes in place of this step, whatever it did. Another plan comes
/// for those about the planned checks. As long as nothing is on GitHub, another build comes for
/// those that only look at the files, so nobody waits for tests that count for nothing then.
fn is_replaced(work: &Work, step: Step) -> bool {
    match step {
        Step::Agree | Step::Reply => true,
        Step::Test | Step::Inspect => work.pushed.is_none(),
        _ => false,
    }
}

impl Work {
    /// Whether the user wants something that no agent has done yet, and nothing is on GitHub.
    /// They want it before others can see the change, and a push can't be taken back.
    pub(super) fn has_orders_to_build(&self) -> bool {
        self.pushed.is_none() && self.open.iter().any(|open| open.order().is_some())
    }

    /// Whether nothing is under way that an order of the user would have to wait for.
    pub(super) fn takes_orders(&self) -> bool {
        let rests = matches!(self.phase, Phase::Checking | Phase::Clean | Phase::WithTeam);
        let may = self.hold.is_some() || rests;
        let is_theirs = self.hold == Some(Hold::TakenOver) || self.base.is_none();
        may && !is_theirs
    }

    /// Whether it asks something that goes away without a review by Copilot, or with another
    /// request for one.
    pub fn asks_about_copilot(&self) -> bool {
        let Some(Hold::Needs(need)) = &self.hold else {
            return false;
        };
        match need {
            Need::StepUnclear(step) | Need::StepFailed { step, .. } => *step == Step::AskCopilot,
            Need::WaitedTooLong(Why::CopilotReview) => true,
            Need::WaitedTooLong(Why::Unreachable) => self.phase == Phase::Doing(Step::AskCopilot),
            Need::Unproven(gaps) => gaps.iter().any(is_about_copilot),
            _ => false,
        }
    }

    /// Whether it asks the user to correct the title or the description. Any other question
    /// about a fix comes while the work is still in that step.
    fn asks_for_words(&self) -> bool {
        let is_about_fix = |need: &Need| {
            matches!(
                need,
                Need::StepFailed {
                    step: Step::Fix,
                    ..
                }
            )
        };
        matches!(&self.hold, Some(Hold::Needs(need)) if is_about_fix(need))
            && self.phase == Phase::Checking
    }

    /// The findings about the title or the description that it asks the user about. What the
    /// user has ordered meanwhile isn't one of them.
    pub fn wrong_words(&self) -> Vec<Open> {
        let asked = self.open.iter().filter(|_| self.asks_for_words());
        let asked = asked.filter(|open| open.order().is_none());
        asked.cloned().collect()
    }
}

/// The work with one order more, which gets the next number.
pub(super) fn with_order(work: Work, order: impl FnOnce(OrderId) -> Open) -> Work {
    let OrderId(number) = work.next_order;
    let order = order(work.next_order);
    Work {
        open: work.open.into_iter().chain([order]).collect(),
        next_order: OrderId(number.saturating_add(1)),
        ..work
    }
}

/// Whether the question is about older files that are in the folder now.
fn is_about_files(hold: &Hold) -> bool {
    use Standstill::{MaybeOldTree, OldTree, Undone};
    matches!(
        hold,
        Hold::Needs(Need::NoProgress {
            sign: OldTree | MaybeOldTree | Undone,
            ..
        })
    )
}

/// Free of its hold and of the tries before it. Whoever goes on after a question
/// has read it.
///
/// What a merge still lacks then, the user can have left out on purpose. So an agent only hears
/// of it after an order of the user, see [`Turn::begin_with`]. The next commit finds it again.
pub(super) fn start_afresh(work: Work) -> Work {
    let work = without_continuation(work);
    let files = if work.hold.as_ref().is_some_and(is_about_files) {
        work.files.answered()
    } else {
        work.files
    };
    let counts = Counts {
        failed: 0,
        red: 0,
        merges: 0,
        reviews: 0,
        trials: 0,
        lost: LOST_TRIES,
        ..work.counts
    };
    let is_other = |open: &&Open| !matches!(open, Open::Lost(_));
    let open = work.open.iter().filter(is_other).cloned().collect();
    Work {
        hold: None,
        wait: None,
        waited: Vec::new(),
        described: None,
        files,
        counts,
        open,
        ..work
    }
}

fn without_continuation(mut work: Work) -> Work {
    work.continue_unchanged = None;
    if let Some(record) = &mut work.step {
        record.before.automatic_continuation = false;
    }
    work
}

/// As many rounds as at the start. The last one stays known, so that a fix that
/// changes nothing is still noticed.
pub(super) fn new_rounds(work: Work) -> Work {
    let last = work.past.last().cloned();
    Work {
        round: 0,
        past: last.into_iter().collect(),
        ..work
    }
}
