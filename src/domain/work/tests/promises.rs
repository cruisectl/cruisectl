//! What must be true whatever happens.

use crate::domain::work::*;
use crate::domain::{Cleanliness, CopilotReview, Gap, cleanliness};

/// What must be true of every single step of the way.
pub fn assert_promises(before: &Work, event: &Event, next: &Next) {
    let after = &next.work;
    let context = || format!("{event:?}\nbefore {before:?}\nafter {after:?}");
    if let Some(open) = &before.step {
        let is_open = after.step.as_ref().is_some_and(|step| step.id == open.id);
        let has_ended = matches!(event,
            Event::Ended { step, .. } | Event::Found { step, .. } if *step == open.id);
        // Nothing depends on a request to Copilot that is still on its way, and nobody may be
        // able to tell what became of it.
        let is_given_up = open.step == Step::AskCopilot
            && matches!(event, Event::User(Wish::AskCopilot | Wish::WithoutCopilot));
        assert!(
            is_open || has_ended || is_given_up,
            "two steps at once: {}",
            context()
        );
    }
    // A program that has ended by itself can't be stopped any more.
    let had_ended = |step: &StepRecord| step.is_gone && !step.is_stopped;
    assert!(
        !before.step.as_ref().is_some_and(had_ended) || !after.was_stopped(),
        "stopped after its end: {}",
        context()
    );
    // Nobody looks before the user has had their say. A split work that is paused still names the
    // part it waits for, but nobody ever looks for the end of that.
    let is_new = after.wait != before.wait || after.hold != before.hold;
    let is_for_part = matches!(after.wait.map(|wait| wait.why), Some(Why::Part { .. }));
    let is_paused_split = is_for_part && after.hold == Some(Hold::Paused);
    let is_both = after.hold.is_some() && after.wait.is_some() && !is_paused_split;
    assert!(!is_new || !is_both, "waits while held: {}", context());
    assert_round_has_a_fix(before, next);
    assert_agent_is_counted(before, event, after);
    assert_facts_are_heeded(before, event, next);
    assert_ready_waits(next);
    assert_first_push_waits(next);
    assert_stands_still(before, next);
    assert_waits_for_parts(before, event, next);
    assert_time_is_quiet(before, event, after);
    assert_tidies_quietly(before, event, after);
    if let Some(Order::Do(record) | Order::LookUp(record)) = &next.order {
        assert_eq!(after.step.as_ref(), Some(record), "{}", context());
        // The user has to know when their folder is free.
        let is_for_user = matches!(next.order, Some(Order::LookUp(_))) && after.may_be_in_folder();
        assert!(after.hold.is_none() || is_for_user, "{}", context());
        assert!(!after.phase.is_over(), "{}", context());
    }
    let is_user = matches!(event, Event::User(_));
    let is_left = before.hold.is_some() && after.hold.is_none();
    assert!(
        !is_left || is_user || after.phase.is_over(),
        "{}",
        context()
    );
    let is_allowed = matches!(
        event,
        Event::User(
            Wish::Go
                | Wish::SendBack(_)
                | Wish::SendNotes { .. }
                | Wish::Pick(_)
                | Wish::Decide { .. }
                | Wish::LeaveRest(_)
        )
    );
    assert!(after.round >= before.round || is_allowed, "{}", context());
    assert!(after.round <= ROUNDS, "{}", context());
    assert!(after.reruns.iter().all(|reruns| reruns.times <= RERUNS));
    assert!(before.pr.is_none() || after.pr.is_some(), "{}", context());
    assert!(before.pushed.is_none() || after.pushed.is_some());
    if before.phase.is_over() {
        assert_eq!(after.phase, before.phase, "{}", context());
    }
    if after.phase == Phase::Clean && !is_user {
        assert_clean(before, event, after);
    }
}

fn assert_round_has_a_fix(before: &Work, next: &Next) {
    let is_fix = matches!(&next.order, Some(Order::Do(record)) if record.step == Step::Fix);
    let rounds = next.work.counts.rounds - before.counts.rounds;
    assert!(rounds <= u32::from(is_fix), "no fix: {next:?}");
}

/// Nobody hears questions about a tidy-up that they haven't seen, and nothing goes away that
/// the user had a say in.
fn assert_tidies_quietly(before: &Work, event: &Event, after: &Work) {
    if after.asks_nobody() {
        let is_question = |hold: &Hold| match hold {
            Hold::Paused | Hold::TakenOver | Hold::AskPush | Hold::Needs(Need::NotReadable(_)) => {
                false
            }
            Hold::Weakened(_) | Hold::Needs(_) => true,
        };
        assert!(!after.hold.as_ref().is_some_and(is_question), "{after:?}");
    }
    let is_new = after.phase == Phase::Dropped && before.phase != Phase::Dropped;
    let is_wanted = *event == Event::User(Wish::Drop) || before.phase == Phase::WithTeam;
    if is_new && !is_wanted {
        let is_unseen = before.is_tidy_up() && before.pushed.is_none();
        let is_ours = is_unseen && !before.tidying.has_say;
        assert!(is_ours, "{event:?} {before:?}");
    }
}

/// While the team gets it, nothing begins.
fn assert_stands_still(before: &Work, next: &Next) {
    let after = &next.work;
    if !after.is_sending {
        return;
    }
    let begins_nothing = match &next.order {
        None | Some(Order::Stop) => true,
        // It only looks whether the folder of the user is free, and that is never a push.
        Some(Order::LookUp(_)) => after.may_be_in_folder(),
        Some(_) => false,
    };
    assert!(begins_nothing, "it stands still: {next:?}");
    assert!(after.pr.is_some() && !after.phase.is_over(), "{after:?}");
    assert!(before.is_sending || !after.is_pushing(), "{after:?}");
}

/// What the parts are taken from stays as it is.
fn assert_waits_for_parts(before: &Work, event: &Event, next: &Next) {
    let after = &next.work;
    if after.is_split() {
        assert_eq!(next.order, None, "{event:?} of {before:?}");
        assert!(!after.is_sending && after.step.is_none(), "{after:?}");
        let mut wait = after.wait.iter();
        assert!(
            wait.all(|wait| matches!(wait.why, Why::Part { .. })),
            "{after:?}"
        );
        assert_eq!(after.pushed, before.pushed);
    }
    let is_end = matches!(
        event,
        Event::PartEnded { .. } | Event::User(Wish::Go | Wish::Drop)
    );
    let is_over = after.phase.is_over();
    assert!(!before.is_split() || after.is_split() || is_end || is_over);
}

fn assert_time_is_quiet(before: &Work, event: &Event, after: &Work) {
    // The engine ended before the next step had begun, and that step may ask.
    let is_between =
        matches!(before.phase, Phase::Doing(_)) && before.step.is_none() && before.wait.is_none();
    if *event == Event::Time && !is_between {
        assert_eq!(after.hold, before.hold, "time asks: {before:?}");
    }
}

/// An agent that may still run has its slot, whatever the work waits for.
fn assert_agent_is_counted(before: &Work, event: &Event, after: &Work) {
    let Event::Found { step, found, .. } = event else {
        return;
    };
    let is_agent = |open: &StepRecord| open.id == *step && open.step.needs_agent();
    let is_unclear = matches!(found, Found::Unclear | Found::Failed { .. });
    if is_unclear && before.step.as_ref().is_some_and(is_agent) {
        assert!(after.runs_agent(), "it may still run: {after:?}");
    }
}

/// A pull request that people read gets no fix by itself, and a work that the
/// user has taken over isn't touched.
fn assert_facts_are_heeded(before: &Work, event: &Event, next: &Next) {
    let Event::Facts(facts) = event else {
        return;
    };
    let after = &next.work;
    let is_ready = facts.pr == PrState::Ready;
    if let Some(Order::Do(record)) = &next.order {
        assert!(!is_ready || record.step == Step::ReadFolder);
    }
    if before.hold == Some(Hold::TakenOver) {
        let before = Work {
            is_ready: after.is_ready,
            is_finishing: after.is_finishing,
            ..before.clone()
        };
        assert_eq!(after, &before, "the user has it: {event:?}");
    }
    if before.phase != Phase::WithTeam && after.phase == Phase::WithTeam {
        assert_eq!(before.left_over(), None, "left behind: {before:?}");
    }
}

/// What the user wants before others can see it doesn't come after that.
fn assert_first_push_waits(next: &Next) {
    if let Some(Order::Do(record)) = &next.order {
        let work = &next.work;
        let waits = work.pushed.is_none() && work.open.iter().any(|open| open.order().is_some());
        assert!(record.step != Step::Push || !waits, "a push: {work:?}");
    }
}

/// Without the user's word, people who read it see no push.
fn assert_ready_waits(next: &Next) {
    if let Some(Order::Do(record)) = &next.order {
        let work = &next.work;
        let may = !work.is_ready || work.is_finishing;
        assert!(record.step != Step::Push || may, "a push: {work:?}");
    }
}

fn assert_clean(before: &Work, event: &Event, after: &Work) {
    assert_eq!(after.open, [], "clean with an open point");
    if before.phase == Phase::Clean && before.hold == after.hold {
        return;
    }
    if after.hold.is_some() {
        return;
    }
    let Event::Facts(facts) = event else {
        panic!("only facts make it clean, not {event:?}");
    };
    let head = after.pushed.clone().expect("pushed");
    if after.copilot.is_expected(Some(&head)) {
        let copilot = &facts.copilot;
        assert_eq!(
            *copilot,
            CopilotReview::Finished,
            "nobody has given up on it"
        );
    }
    match cleanliness(&facts.evidence) {
        Cleanliness::Clean(clean) => assert_eq!(clean, head),
        Cleanliness::Unknown(gaps) => {
            let is_missed = |gap: &Gap| !after.copilot.ignores(gap, Some(&head));
            assert!(!gaps.iter().any(is_missed), "{gaps:?}");
        }
        Cleanliness::NotClean { flaws, .. } => panic!("clean with {flaws:?}"),
    }
    let nothing = Some(Vec::new());
    assert_eq!(
        facts.findings, nothing,
        "clean without a review that says so"
    );
    assert_eq!(facts.disputes, [], "the agent has settled it alone");
    assert!(!facts.wants_review, "nobody has seen what was rejected");
    assert_eq!(facts.weakened, []);
    if let Some(trial) = &facts.trial {
        assert_eq!(after.tried, after.pushed, "nobody has tried this commit");
        assert_eq!(trial.findings, Some(Vec::new()), "the app has a fault");
        assert!(!trial.wants_another, "nobody has seen what was rejected");
    }
}

/// Steps of an agent since the user had a say, and the reviews and the trials of them.
#[derive(Default)]
pub struct Tally {
    agents: usize,
    reviews: usize,
    trials: usize,
}

impl Tally {
    /// Without the user, the agents come to an end.
    pub fn count(&mut self, before: &Work, event: &Event, next: &Next) {
        if matches!(event, Event::User(_)) && next.work != *before {
            *self = Self::default();
        }
        if let Event::Ended {
            end: StepEnd::Done(Yield::Reviewed),
            ..
        }
        | Event::Found {
            found: Found::Done(Yield::Reviewed),
            ..
        } = event
        {
            let is_review = |open: &StepRecord| open.step == Step::Review;
            self.reviews += usize::from(before.step.as_ref().is_some_and(is_review));
        }
        if let Event::Ended {
            end: StepEnd::Done(Yield::Tried | Yield::NothingToTry),
            ..
        }
        | Event::Found {
            found: Found::Done(Yield::Tried | Yield::NothingToTry),
            ..
        } = event
        {
            let is_trial = |open: &StepRecord| open.step == Step::Try;
            self.trials += usize::from(before.step.as_ref().is_some_and(is_trial));
        }
        assert!(self.trials <= 3, "trials without end: {before:?}");
        if let Some(Order::Do(record)) = &next.order {
            self.agents += usize::from(record.step.needs_agent());
        }
        assert!(self.reviews <= 8, "reviews without end: {before:?}");
        assert!(self.agents <= 60, "agents without end: {before:?}");
    }
}
