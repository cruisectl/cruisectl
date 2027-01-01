//! What a work does when something happens.

use jiff::{SignedDuration, Timestamp};

use super::copilot::Missing;
use super::files::Seen;
use super::judge::{disputes, fingerprints, has_no_check, has_read_no_check, is_running, points};
use super::points::{all_points, each_once, fixable_points};
use super::rules::{TIME_TO_START, WaitKind};
use super::turn::{Turn, remember_round};
use super::waiting::forget;
use super::{
    Counts, Event, Facts, Hold, LoopRules, Need, Next, Open, Phase, PrState, RoundMark, Standstill,
    Step, Verdict, Why, Work, judge, title,
};
use crate::domain::{CopilotReview, Gap};

/// The work after the event, and what to do now. An event that doesn't fit
/// changes nothing.
pub fn next(work: &Work, event: &Event, rules: &LoopRules, now: Timestamp) -> Next {
    let turn = Turn { rules, now };
    let next = if work.is_sending {
        turn.while_sending(work.clone(), event)
    } else if work.is_split() {
        turn.while_split(work.clone(), event)
    } else {
        after(work.clone(), event, turn)
    };
    let next = with_doubt(work, event, next);
    if next.work.hold == work.hold {
        return next;
    }
    if is_rest_of(next.work.hold.as_ref(), work.hold.as_ref()) {
        // The user answers its points one after the other, and has seen all of them.
        return next;
    }
    // Also when a question was answered: an old answer must not count for what comes then.
    let since = after_that(work.since, now).max(next.work.since);
    let work = Work { since, ..next.work };
    Next { work, ..next }
}

/// Remembers it if a step is still open after its end or a look at it: nobody knows then how it
/// went, unless the user has stopped it. `work` is from before.
fn with_doubt(work: &Work, event: &Event, next: Next) -> Next {
    let (Event::Ended { step: id, .. } | Event::Found { step: id, .. }) = event else {
        return next;
    };
    let is_open = next.work.step.as_ref().is_some_and(|step| step.id == *id);
    if !is_open || work.is_held_by_user() {
        return next;
    }
    let work = next.work.with_lost_end();
    Next { work, ..next }
}

fn is_rest_of(new: Option<&Hold>, old: Option<&Hold>) -> bool {
    let (Some(Hold::Needs(new)), Some(Hold::Needs(old))) = (new, old) else {
        return false;
    };
    match (new, old) {
        (Need::Disputed(_), Need::Disputed(_)) | (Need::NotesRefused(_), Need::NotesRefused(_)) => {
            true
        }
        (
            Need::LinesLost { files, main },
            Need::LinesLost {
                files: all,
                main: old,
            },
        ) => main == old && files.iter().all(|left| all.contains(left)),
        _ => false,
    }
}

/// Now, but never before or at `since`, also if the clock of the computer went back meanwhile.
/// So an answer from a window that still shows the time before doesn't count any more.
pub(super) fn after_that(since: Timestamp, now: Timestamp) -> Timestamp {
    let later = since.saturating_add(SignedDuration::from_millis(1));
    later.map_or(now, |later| later.max(now))
}

pub(super) fn after(work: Work, event: &Event, turn: Turn<'_>) -> Next {
    match event {
        Event::Ended { step, end, spent } => turn.ended(work, *step, end, *spent),
        Event::Found { step, found, spent } => turn.found(work, *step, found, *spent),
        _ if work.phase.is_over() => Next::rest(work),
        Event::Start => turn.start(work),
        Event::Facts(facts) => turn.facts(work, facts),
        Event::User(wish) => turn.user(work, wish),
        // A work that waits for its parts never comes here.
        Event::PartBegan { .. } | Event::PartEnded { .. } => Next::rest(work),
        Event::Time => turn.time(work),
    }
}

impl Turn<'_> {
    fn start(self, work: Work) -> Next {
        match work.phase {
            _ if work.hold.is_some() => Next::rest(work),
            Phase::Queued if work.step.is_none() => self.go_to(work, Step::Folder),
            // The time and the price are looked at again, as the limits may have
            // changed since.
            Phase::Doing(step) if work.waits_for_agent() => match self.refusal(&work, step) {
                Some(need) => self.ask(work, need),
                None => self.begin(work, step),
            },
            _ => Next::rest(work),
        }
    }

    fn facts(self, work: Work, facts: &Facts) -> Next {
        let is_with_team = work.phase == Phase::WithTeam;
        let rests = matches!(work.phase, Phase::Checking | Phase::Clean);
        let is_ready = facts.pr == PrState::Ready;
        // Also a held work has to know it, for the time when it goes on. Facts
        // that are older than the user's word don't take it back.
        let is_draft_again = work.is_ready && !is_ready;
        let work = Work {
            is_ready,
            is_finishing: work.is_finishing && !is_draft_again,
            ..work
        };
        match facts.pr {
            _ if work.hold == Some(Hold::TakenOver) => return Next::rest(work),
            PrState::Merged => return self.finish(work, Phase::Merged),
            PrState::Closed if is_with_team => return self.finish(work, Phase::Dropped),
            _ if work.hold.is_some() || work.pr.is_none() => return Next::rest(work),
            _ => {}
        }
        // What the user wants all the same goes its way, but only that.
        let is_news = is_ready && !is_with_team && (rests || !work.is_finishing);
        match work.pr.clone() {
            _ if is_news => self.became_ready(work, facts),
            _ if is_with_team => self.look_after(work, facts),
            _ if !rests => Next::rest(work),
            Some(pr) if facts.pr == PrState::Closed => {
                self.ask(self.enter(work, Phase::Checking), Need::PrClosed(pr))
            }
            _ => self.follow(work, facts),
        }
    }

    /// Does what the verdict says.
    fn follow(self, work: Work, facts: &Facts) -> Next {
        let work = title::remember(with_review(work, facts), facts);
        let work = with_unchecked(work, facts);
        let verdict = judge(&work, facts);
        if verdict == Verdict::Clean {
            return self.clean(work, facts);
        }
        let work = self.enter(work, Phase::Checking);
        if verdict == Verdict::AskCopilot {
            return self.ask_copilot_again(work, facts);
        }
        if let Verdict::Wait(why) = verdict {
            return self.wait_on(without_past_waits(work, why, facts), why);
        }
        let work = Work {
            described: None,
            waited: Vec::new(),
            ..work
        };
        let with = |open: Vec<Open>| {
            let work = remember_round(work.clone(), fingerprints(&work, facts));
            Work { open, ..work }
        };
        match verdict {
            Verdict::Weakened(ids) => self.hold(work, Hold::Weakened(ids)),
            Verdict::Review if work.reviewed == work.pushed => self.go_to(work, Step::Review),
            Verdict::Review => self.go_to(work, Step::AskCopilot),
            Verdict::Try => self.go_to(work, Step::Try),
            Verdict::Retitle => self.go_to(title::with_try(work, facts), Step::Retitle),
            Verdict::Rerun { run, attempt } => self.go_to(work, Step::Rerun { run, attempt }),
            Verdict::MergeMain(open) => {
                let work = with(open);
                let counts = Counts {
                    merges: work.counts.merges.saturating_add(1),
                    ..work.counts
                };
                self.go_to(Work { counts, ..work }, Step::MergeMain)
            }
            Verdict::Fix(open) => self.start_round(with(open)),
            Verdict::Ask(need) => match &need {
                Need::RoundsUsed(open) | Need::NoProgress { open, .. } => {
                    self.ask(with(open.clone()), need)
                }
                // If the user tells the agent what to fix, it has to know where.
                Need::CheckElsewhere { .. } => {
                    let open = points(&work, fixable_points(&work, facts));
                    self.ask(Work { open, ..work }, need)
                }
                _ => self.ask(work, need),
            },
            Verdict::Wait(_) | Verdict::AskCopilot | Verdict::Clean => Next::rest(work),
        }
    }

    /// Asks for the review by Copilot that is missing, or goes on without it.
    fn ask_copilot_again(self, work: Work, facts: &Facts) -> Next {
        let head = work.pushed.clone();
        let copilot = work.copilot.clone();
        let copilot = if self.rules.copilot {
            match copilot.missing(&facts.copilot, self.now) {
                Missing::Wait => return self.wait_on(work, Why::CopilotReview),
                Missing::Ask => {
                    let waited = Vec::new();
                    return self.go_to(Work { waited, ..work }, Step::AskCopilot);
                }
                Missing::Judge(says) => {
                    let who = "Copilot".into();
                    let gap = Gap::AiReviewUnclear { who, says };
                    return self.ask(work, Need::Unproven(vec![gap]));
                }
                Missing::LeaveOut(why) => copilot.left_out(head.as_ref(), why),
            }
        } else {
            copilot.not_in_settings(head.as_ref())
        };
        // Nothing is expected of Copilot now, so this doesn't lead back here.
        self.follow(Work { copilot, ..work }, facts)
    }

    /// The text of the pull request says it first, then the work is clean. The text also has a
    /// line for each criterion, so another one there needs another text.
    fn clean(self, work: Work, facts: &Facts) -> Next {
        let known = facts.criteria.as_ref();
        let is_same = known.is_none_or(|now| work.described_criteria.as_ref() == Some(now));
        let is_described = work.described == work.pushed && is_same;
        let work = Work {
            open: Vec::new(),
            waited: Vec::new(),
            described: work.pushed.clone(),
            ..work
        };
        if is_described {
            let wait = None;
            Next::rest(Work {
                wait,
                ..self.enter(work, Phase::Clean)
            })
        } else {
            // Whoever writes it says at the end what it is about.
            let described_criteria = None;
            let work = Work {
                described_criteria,
                ..work
            };
            self.go_to(work, Step::Describe)
        }
    }

    /// Somebody marked it as ready, so people may read it. What was being fixed
    /// is a question from now on.
    pub(super) fn now_with_team(self, work: Work, facts: &Facts) -> Next {
        let next = self.give_to_team(work);
        if next.order.is_some() {
            return next;
        }
        self.look_after(next.work, facts)
    }

    /// People read it now, so the loop only tells the user what came up, and
    /// that once. The newest commit may be from a colleague.
    fn look_after(self, work: Work, facts: &Facts) -> Next {
        let head = Some(facts.evidence.head.clone());
        let seen = Work {
            pushed: head.clone(),
            reviewed: head,
            ..work.clone()
        };
        let is_done = |why| matches!(why, Why::OwnReview | Why::Answers);
        if matches!(judge(&seen, facts), Verdict::Wait(why) if !is_done(why)) {
            return Next::rest(work);
        }
        // No reviewer looks at these any more, so what the agent has rejected by itself would
        // be settled without a word.
        let rejected = disputes(&work, facts).into_iter();
        let rejected = rejected.chain(facts.unjudged.clone());
        let points = points(&work, all_points(&work, facts)).into_iter();
        let points = each_once(points.chain(rejected));
        let is_new = |point: &&Open| !work.open.iter().any(|old| is_same(old, point));
        let new: Vec<Open> = points.iter().filter(is_new).cloned().collect();
        let is_order = |open: &&Open| open.order().is_some();
        let orders = work.open.iter().filter(is_order).cloned();
        let work = Work {
            open: orders.chain(points).collect(),
            ..work.clone()
        };
        if new.is_empty() {
            Next::rest(work)
        } else {
            self.ask(work, Need::NotCleanWithTeam(new))
        }
    }

    /// What the files after a fix say against it. `left` are the points that it
    /// did nothing for if it changed no file.
    pub(super) fn standstill(work: &Work, seen: Seen, left: &[Open]) -> Option<Standstill> {
        let is_of_past = |mark: &RoundMark| work.tree() == Some(&mark.tree);
        let is_known = work.past.iter().any(is_of_past);
        let is_undo = |open: &Open| matches!(open, Open::Undo { .. });
        let is_old = seen == Seen::Old || is_known;
        if seen == Seen::Same {
            let has_orders = left.iter().any(|open| open.order().is_some());
            let is_red = work.red_files.is_some() && work.red_files.as_ref() == work.tree();
            (is_known || is_red || has_orders).then_some(Standstill::NothingChanged)
        } else if is_old && left.iter().any(is_undo) {
            Some(Standstill::Undone)
        } else if is_old {
            Some(Standstill::OldTree)
        } else {
            (seen == Seen::MaybeOld).then_some(Standstill::MaybeOldTree)
        }
    }
}

/// A review can come after the work has given up on it, or because somebody asked for it by
/// hand. Then the pull request may no longer say that there is none.
fn with_review(work: Work, facts: &Facts) -> Work {
    let head = Some(&facts.evidence.head).filter(|head| work.pushed.as_ref() == Some(head));
    if head.is_some() && facts.copilot == CopilotReview::Waiting {
        let copilot = work.copilot.with_running();
        return Work { copilot, ..work };
    }
    let head = head.filter(|_| facts.copilot == CopilotReview::Finished);
    match head.and_then(|head| work.copilot.has_come(head)) {
        Some(copilot) => Work {
            copilot,
            described: None,
            ..work
        },
        None => work,
    }
}

/// Remembers whether the repo starts any check at all.
fn with_unchecked(work: Work, facts: &Facts) -> Work {
    let head = Some(&facts.evidence.head).filter(|head| work.pushed.as_ref() == Some(head));
    let unchecked = match head {
        Some(_) if !has_no_check(facts) => None,
        // The older one still says it, and this one has to be another one for that.
        Some(_) if work.unchecked.is_some() => return work,
        Some(head) if has_read_no_check(facts) && facts.since_push >= TIME_TO_START => {
            Some(head.clone())
        }
        _ => return work,
    };
    Work { unchecked, ..work }
}

/// Without the waits that this look shows to be over. While GitHub doesn't
/// answer, nobody knows whether the checks have ended.
fn without_past_waits(work: Work, why: Why, facts: &Facts) -> Work {
    let is_known = !matches!(why, Why::Unreachable | Why::OtherHead);
    let is_over = match why.kind() {
        Some(WaitKind::Outage) if is_known && !is_running(facts) => Some(WaitKind::Checks),
        // A review may stay away all the same while a check runs.
        Some(WaitKind::Checks) if !waits_for_review(&work) => Some(WaitKind::Outage),
        _ => None,
    };
    let waited = match is_over {
        Some(kind) => forget(work.waited, kind),
        None => work.waited,
    };
    Work { waited, ..work }
}

fn waits_for_review(work: &Work) -> bool {
    let is_review = |why| matches!(why, Why::AiReview | Why::CopilotReview | Why::OwnReview);
    work.waited.iter().any(|waited| is_review(waited.why))
}

/// Whether both are the same point, also at another commit.
pub(super) fn is_same(a: &Open, b: &Open) -> bool {
    match (a, b) {
        (Open::Check { name: a, .. }, Open::Check { name: b, .. }) => a == b,
        (Open::Conflict(_), Open::Conflict(_)) => true,
        _ => a == b,
    }
}
