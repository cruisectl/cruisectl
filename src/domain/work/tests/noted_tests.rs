//! Notes of the user on lines, which go back to the agent together.

use uuid::Uuid;

use super::support::*;
use crate::domain::samples::noted;
use crate::domain::work::*;
use crate::domain::{LineRemark, Sha};

/// Each number is another note.
pub fn noted_at(number: u64) -> Noted {
    let note = LineRemark {
        id: Uuid::from_u128(u128::from(number)),
        body: format!("Rename {number}."),
        ..noted().note
    };
    Noted {
        note,
        commit: clean_work().pushed,
        may_not_fit: false,
        is_wanted: false,
    }
}

fn point(order: u64, number: u64) -> Open {
    Open::Noted {
        id: OrderId(order),
        note: noted_at(number),
    }
}

fn send(text: &str, notes: impl IntoIterator<Item = u64>) -> Wish {
    Wish::SendNotes {
        text: text.into(),
        notes: notes.into_iter().map(noted_at).collect(),
    }
}

fn clean_work() -> Work {
    let mut work = checking(queued());
    for _ in 0..50 {
        work = match (&work.step, work.phase) {
            (None, Phase::Clean) => return work,
            (None, _) => told(&work, facts(&work)).work,
            (Some(_), _) => super::support::send(&work, &well(&work)).work,
        };
    }
    panic!("it never gets clean: {work:?}");
}

#[test]
fn notes_go_to_the_agent_together_with_the_text() {
    let next = wish(&clean_work(), send("Also for Visa", [7, 8])).work;
    let text = Open::Wish {
        id: OrderId(1),
        text: "Also for Visa".into(),
    };
    assert_eq!(next.open, [text, point(2, 7), point(3, 8)]);
    assert_eq!((next.phase, next.round), (Phase::Doing(Step::Fix), 1));
    let done = checking(next);
    assert_eq!(done.open, [], "the agent was told");
}

#[test]
fn notes_need_no_text() {
    for blank in ["", " \n\u{200b}"] {
        let next = wish(&clean_work(), send(blank, [7])).work;
        assert_eq!(next.open, [point(1, 7)]);
        assert_eq!(next.phase, Phase::Doing(Step::Fix));
    }
    let work = clean_work();
    assert_eq!(wish(&work, send(" ", [])), Next::rest(work));
}

/// The engine can end between saving the work and taking the notes off the list of the user.
#[test]
fn an_agent_gets_the_same_note_only_once() {
    let sent = wish(&clean_work(), send("", [7])).work;
    let paused = wish(&sent, Wish::Pause).work;
    let changed = Noted {
        note: LineRemark {
            body: "Rename it all.".into(),
            ..noted_at(7).note
        },
        ..noted_at(7)
    };
    assert_eq!(
        paused.new_notes(vec![noted_at(7), noted_at(8), changed.clone()]),
        [noted_at(8), changed]
    );
    let again = wish(&paused, send("Go on", [7, 8])).work;
    let orders = again.open.iter().filter(|open| open.order().is_some());
    assert_eq!(orders.count(), 3, "{:?}", again.open);
}

#[test]
fn notes_are_refused_if_the_agent_can_do_nothing_about_them() {
    let work = clean_work();
    let refuses = |work: &Work, notes: &[Noted], why: NotNoted| {
        assert_eq!(work.why_not_noted(notes), Some(why), "{:?}", work.phase);
        let notes = notes.to_vec();
        let text = "Also this".into();
        let next = wish(work, Wish::SendNotes { text, notes });
        assert_eq!(next, Next::rest(work.clone()), "{why:?}");
    };
    let one = [noted_at(7)];
    assert_eq!(work.why_not_noted(&one), None);

    refuses(&wish(&work, Wish::TakeOver).work, &one, NotNoted::NotNow);
    refuses(&wish(&work, Wish::Drop).work, &one, NotNoted::NotNow);
    // Nothing begins before its parts are over.
    refuses(&wish(&work, Wish::Split(2)).work, &one, NotNoted::NotNow);
    refuses(&until(queued(), Step::Build), &one, NotNoted::NotNow);
    // Its folder isn't there yet.
    let new = wish(&until(queued(), Step::Folder), Wish::Pause).work;
    refuses(&new, &one, NotNoted::NotNow);
    // Nothing is built yet, so no line there is about the work of an agent.
    for step in [Step::Prepare, Step::Readiness, Step::Plan] {
        let planned = wish(&until(queued(), step), Wish::Pause).work;
        refuses(&planned, &one, NotNoted::NotNow);
    }

    let most = u64::try_from(MOST_NOTED).expect("small");
    let many: Vec<Noted> = (0..most).map(noted_at).collect();
    assert_eq!(work.why_not_noted(&many), None);
    let more: Vec<Noted> = (0..=most).map(noted_at).collect();
    refuses(&work, &more, NotNoted::TooMany);

    let long = |letters: usize| {
        let mut one = noted_at(7);
        one.note.body = "é".repeat(letters);
        one
    };
    assert_eq!(work.why_not_noted(&[long(LONGEST_NOTED)]), None);
    refuses(&work, &[long(LONGEST_NOTED + 1)], NotNoted::TooLong);
}

fn on_folder(number: u64) -> Noted {
    Noted {
        commit: Some(Sha::of_files("9f8e")),
        ..noted_at(number)
    }
}

#[test]
fn notes_on_the_files_go_to_the_agent_that_builds() {
    for step in [Step::Test, Step::Inspect] {
        let paused = wish(&until(queued(), step), Wish::Pause).work;
        assert_eq!((&paused.pr, &paused.pushed), (&None, &None), "{step:?}");
        let note = on_folder(7);
        assert_eq!(paused.why_not_noted(std::slice::from_ref(&note)), None);
        let notes = vec![note.clone()];
        let text = String::new();
        let sent = wish(&paused, Wish::SendNotes { text, notes });
        let mut begun = begun_until(&sent, Step::Build);
        // Tests can change files, so the folder is read after them.
        begun.retain(|begun| *begun != Step::ReadFolder);
        // Nobody waits for tests of files that change anyway.
        assert_eq!(begun, [Step::Build], "{step:?}");
        let sent = sent.work;
        let id = OrderId(1);
        // Nothing has been committed since, so the user saw the newest lines.
        assert_eq!(sent.open, [Open::Noted { id, note }], "{step:?}");
        assert_eq!(sent.hold, None);

        let built = until(sent, Step::Build);
        let record = built.step.as_ref().expect("a step");
        assert_eq!(record.before.told, built.open, "{step:?}");
        assert_eq!(built.phase, Phase::Doing(Step::Build), "{step:?}");
        let done = checking(built);
        assert_eq!((&*done.open, done.has_done(id)), (&[][..], true));
    }
}

/// The steps that begin after this, up to the first one of this kind.
fn begun_until(next: &Next, step: Step) -> Vec<Step> {
    let (mut next, mut begun) = (next.clone(), Vec::new());
    for _ in 0..50 {
        if let Some(Order::Do(record)) = &next.order {
            begun.push(record.step);
            if record.step == step {
                return begun;
            }
        }
        next = super::support::send(&next.work, &well(&next.work));
    }
    panic!("it never gets there: {begun:?}");
}

/// The orders that the agent hears with each step of its own, until the first push begins.
fn told_before_push(work: Work) -> Vec<(Step, usize)> {
    let (mut work, mut told) = (work, Vec::new());
    for _ in 0..50 {
        let next = super::support::send(&work, &well(&work));
        if let Some(Order::Do(record)) = &next.order {
            if record.step == Step::Push {
                assert_eq!(next.work.open, [], "a note is still open");
                return told;
            }
            if record.step.needs_agent() {
                told.push((record.step, record.before.told.len()));
            }
        }
        work = next.work;
    }
    panic!("it never pushes: {work:?}");
}

/// The user saw the files before anybody else did, and wants the note done before that ends. It
/// can come at any time, and nobody can take back a push.
#[test]
fn nothing_is_pushed_while_a_note_waits() {
    let built_once = [(Step::Build, 1)];
    for step in [
        Step::Build,
        Step::Test,
        Step::Commit,
        Step::Inspect,
        Step::Push,
    ] {
        for is_done in [true, false] {
            let paused = wish(&until(queued(), step), Wish::Pause).work;
            let found = if is_done && step != Step::Push {
                Found::Done(good(&paused))
            } else {
                Found::NotDone
            };
            let sent = send_on_folder(&paused, 7);
            let work = super::support::send(&sent, &finds(&sent, found)).work;
            assert_eq!(
                told_before_push(work.clone()),
                built_once,
                "{step:?} {is_done}"
            );
            let done = checking(work);
            assert!(done.has_done(OrderId(1)), "{step:?} {is_done}");
        }
    }
}

fn send_on_folder(work: &Work, number: u64) -> Work {
    let notes = vec![on_folder(number)];
    let text = String::new();
    wish(work, Wish::SendNotes { text, notes }).work
}

/// It is at work on the first one, and has come to its end when the second one is there.
#[test]
fn a_second_note_is_built_before_the_push_too() {
    let paused = wish(&until(queued(), Step::Test), Wish::Pause).work;
    let build = until(send_on_folder(&paused, 7), Step::Build);
    let paused = wish(&build, Wish::Pause).work;
    let end = Found::Done(good(&paused));
    let sent = send_on_folder(&paused, 8);
    let work = super::support::send(&sent, &finds(&sent, end)).work;
    assert_eq!(told_before_push(work), [(Step::Build, 1)]);
}

/// Nobody knows whether the user has done it there, so the agent looks.
#[test]
fn a_note_is_built_before_the_push_after_the_user_had_the_folder() {
    let paused = wish(&until(queued(), Step::Test), Wish::Pause).work;
    let end = Found::Done(good(&paused));
    let tested = super::support::send(&paused, &finds(&paused, end)).work;
    let sent = send_on_folder(&tested, 7);
    assert_eq!((sent.phase, &sent.step), (Phase::Doing(Step::Build), &None));
    let back = hand_back(&wish(&sent, Wish::TakeOver).work).work;
    assert_eq!(back.phase, Phase::Doing(Step::Test));
    assert_eq!(told_before_push(back), [(Step::Build, 1)]);
}

/// Then nobody knows which files were there in between. So the user is asked about the note
/// before anything is pushed.
#[test]
fn a_note_is_a_question_before_the_push_if_the_user_took_the_folder_from_a_build() {
    let paused = wish(&until(queued(), Step::Test), Wish::Pause).work;
    let build = until(send_on_folder(&paused, 7), Step::Build);
    let taken = wish(&build, Wish::TakeOver).work;
    let taken = super::support::send(&taken, &ends(&taken, StepEnd::Stopped)).work;
    let mut work = hand_back(&taken).work;
    while work.hold.is_none() {
        work = super::support::send(&work, &well(&work)).work;
    }
    assert_eq!(work.pushed, None);
    assert!(
        matches!(&work.hold, Some(Hold::Needs(Need::NoProgress { open, .. })) if open.len() == 1),
        "{:?}",
        work.hold
    );
    assert_eq!(told_before_push(wish(&work, Wish::Go).work), []);
}

/// "Ready to push" would be wrong as long as a note waits.
#[test]
fn a_work_that_asks_before_it_pushes_builds_the_note_first() {
    let rules = LoopRules {
        ask_before_push: true,
        ..LoopRules::default()
    };
    let paused = wish(&until(queued(), Step::Commit), Wish::Pause).work;
    let mut work = send_on_folder(&paused, 7);
    let mut builds = 0;
    while work.hold.is_none() {
        let next = next(&work, &well(&work), &rules, now());
        let is_build = |record: &StepRecord| record.step == Step::Build;
        builds += usize::from(matches!(&next.order, Some(Order::Do(record)) if is_build(record)));
        work = next.work;
    }
    assert_eq!((builds, &work.hold), (1, &Some(Hold::AskPush)));
    assert_eq!(work.open, []);
    let pushes = next(&work, &Event::User(Wish::Go), &rules, now()).work;
    assert_eq!(pushes.step.map(|record| record.step), Some(Step::Push));
}

/// GitHub has the branch by then, so another round tells the agent as always.
#[test]
fn a_push_that_has_arrived_is_not_built_again() {
    let paused = wish(&until(queued(), Step::Push), Wish::Pause).work;
    let end = Found::Done(good(&paused));
    let sent = send_on_folder(&paused, 7);
    let work = super::support::send(&sent, &finds(&sent, end)).work;
    let waits = checking(work);
    assert!(waits.pr.is_some());
    assert_eq!(waits.open.len(), 1);
    assert!(!waits.has_done(OrderId(1)));
}

/// Its tests may have ended well, and then the fix is pushed before the next one begins.
#[test]
fn after_the_first_push_the_step_that_was_paused_ends_first() {
    let fix = until(wish(&clean_work(), send("", [7])).work, Step::Fix);
    for step in [Step::Test, Step::Inspect] {
        let paused = wish(&until(fix.clone(), step), Wish::Pause).work;
        let next = wish(&paused, send("", [8]));
        let looks = matches!(&next.order, Some(Order::LookUp(record)) if record.step == step);
        assert!(looks, "{step:?}: {:?}", next.order);
        assert_eq!(next.work.phase, Phase::Doing(step));
    }
}

/// What was in no commit then is in one now, and more can have changed with it.
#[test]
fn a_note_on_the_files_is_older_than_any_push() {
    let work = clean_work();
    assert!(work.is_ahead_of(&on_folder(7)));
    let pushed = None;
    assert!(!Work { pushed, ..work }.is_ahead_of(&on_folder(7)));
}

/// Those that it hasn't done yet count too.
#[test]
fn notes_that_are_still_open_count_for_the_limits() {
    let sent = wish(&clean_work(), send("", [7])).work;
    let paused = wish(&sent, Wish::Pause).work;
    let most = u64::try_from(MOST_NOTED).expect("small");
    let many: Vec<Noted> = (100..100 + most).map(noted_at).collect();
    assert_eq!(paused.why_not_noted(&many), Some(NotNoted::TooMany));
    assert_eq!(paused.why_not_noted(&many[1..]), None);
}

#[test]
fn notes_on_what_the_team_has_are_finished_for_them() {
    let work = wish(&clean_work(), Wish::Sent(Told::default())).work;
    let next = wish(&work, send("", [7])).work;
    assert_eq!(next.phase, Phase::Doing(Step::Fix));
    assert!(next.is_finishing);
}

#[test]
fn a_question_shows_the_words_of_a_note() {
    let hold = Hold::Needs(Need::RoundsUsed(vec![point(1, 7), point(2, 8)]));
    let texts = ["src/card.rs:1-3: Rename 7.", "src/card.rs:1-3: Rename 8."];
    assert_eq!(hold.unsaid(), texts);
    let details = hold.details().concat();
    assert!(details.contains("2 notes of yours on lines"), "{details}");
    let left = LeftOver {
        orders: vec![point(1, 7)],
        ..LeftOver::default()
    };
    assert!(
        left.to_string().contains("a note of yours on a line"),
        "{left}"
    );
    assert_eq!(left.unsaid(), texts[..1]);
}

/// By then, nothing else has the note any more.
#[test]
fn a_question_says_which_note_may_not_fit() {
    let says = |commit: Option<Sha>| {
        let mut note = noted_at(7);
        note.may_not_fit = true;
        note.commit = commit;
        note.note.from = None;
        note.note.path = "src/\n│ card.rs".into();
        let id = OrderId(1);
        let hold = Hold::Needs(Need::RoundsUsed(vec![Open::Noted { id, note }]));
        hold.unsaid().concat()
    };
    let lost = "src/ │ card.rs:3 (the code has changed): Rename 7.";
    assert_eq!(says(None), lost);
    let maybe = "src/ │ card.rs:3 (the code may have changed): Rename 7.";
    assert_eq!(says(Some(Sha("0ld".into()))), maybe);
}

/// Its fix isn't on GitHub yet, and the list of the user can still have the note after a crash.
#[test]
fn a_note_that_is_done_but_not_pushed_is_not_given_again() {
    let mut work = wish(&clean_work(), send("", [7])).work;
    for _ in 0..9 {
        if work.carried_out.is_empty() {
            work = super::support::send(&work, &well(&work)).work;
        }
    }
    assert_eq!(work.carried_out, [point(1, 7)]);
    assert_eq!(
        work.new_notes(vec![noted_at(7), noted_at(8)]),
        [noted_at(8)]
    );
}

/// The page can be behind, so the user didn't see any doubt.
#[test]
fn a_note_on_an_older_commit_may_not_fit() {
    let old = Noted {
        commit: Some(Sha("0ld".into())),
        ..noted_at(7)
    };
    let work = clean_work();
    let notes = vec![old.clone(), noted_at(8)];
    let text = String::new();
    let next = wish(&work, Wish::SendNotes { text, notes }).work;
    let may_not_fit = next.open.iter().map(|open| match open {
        Open::Noted { note, .. } => (note.commit == work.pushed, note.may_not_fit),
        _ => panic!("{open:?}"),
    });
    assert_eq!(
        may_not_fit.collect::<Vec<_>>(),
        [(false, true), (true, false)]
    );
}

fn reject(point: Open, reason: &str) -> Answer {
    let how = Settled::Rejected(reason.into());
    Answer { point, how }
}

fn change(point: &Open) -> Answer {
    changed(point).expect("a note")
}

/// A fix with these notes has come to its end and says this.
fn fixed(numbers: &[u64], answers: Vec<Answer>) -> Work {
    let work = wish(&clean_work(), send("", numbers.iter().copied())).work;
    end_fix(&work, answers)
}

fn end_fix(work: &Work, answers: Vec<Answer>) -> Work {
    let work = until(work.clone(), Step::Fix);
    let tree = Tree(format!("fix {}", work.counts.steps));
    let end = StepEnd::Done(with_answers(tree, answers));
    super::support::send(&work, &ends(&work, end)).work
}

fn refused(order: u64, number: u64, reason: Option<&str>) -> RefusedNote {
    RefusedNote {
        id: OrderId(order),
        note: noted_at(number),
        reason: reason.map(str::to_owned),
    }
}

fn decide(work: &Work, point: Open, is_wanted: bool) -> Work {
    wish(work, Wish::Decide { point, is_wanted }).work
}

const WHY: &str = "The name is used elsewhere.";

/// One was refused, and the other one is done and pushed.
fn asked() -> Work {
    let work = fixed(
        &[7, 8],
        vec![reject(point(1, 7), WHY), change(&point(2, 8))],
    );
    checking(work)
}

#[test]
fn a_note_that_the_agent_refuses_is_a_question_once_the_rest_is_pushed() {
    let fixed = fixed(
        &[7, 8],
        vec![reject(point(1, 7), WHY), change(&point(2, 8))],
    );
    assert_eq!(
        (fixed.phase, &fixed.hold),
        (Phase::Doing(Step::Test), &None)
    );
    assert_eq!(
        (&fixed.open[..], &fixed.begun[..]),
        (&[][..], &[OrderId(2)][..])
    );
    assert_eq!(fixed.carried_out, [point(2, 8)]);

    let work = checking(fixed);
    assert_eq!(need(&work), &Need::NotesRefused(vec![point(1, 7)]));
    assert_eq!(work.refused_notes, [refused(1, 7, Some(WHY))]);
    assert_eq!(work.reviewed, work.pushed);
    assert_eq!(work.carried_out, []);
}

/// Otherwise it would look as if it were done.
#[test]
fn a_note_that_the_agent_says_nothing_about_is_a_question_too() {
    for answers in [
        vec![],
        vec![reject(point(1, 7), " \u{200b}")],
        vec![reject(point(2, 7), WHY)],
    ] {
        let work = checking(fixed(&[7], answers));
        assert_eq!(need(&work), &Need::NotesRefused(vec![point(1, 7)]));
        assert_eq!(work.refused_notes, [refused(1, 7, None)]);
    }
}

/// It said why, so nobody has to ask why nothing has changed.
#[test]
fn an_agent_that_refuses_all_notes_needs_no_change() {
    let sent = wish(&clean_work(), send("", [7])).work;
    let sent = until(sent, Step::Fix);
    let end = |how: Settled| {
        let tree = last_files(&sent);
        let point = point(1, 7);
        StepEnd::Done(with_answers(tree, vec![Answer { point, how }]))
    };
    let refuses = ends(&sent, end(Settled::Rejected(WHY.into())));
    let work = checking(super::support::send(&sent, &refuses).work);
    assert_eq!(need(&work), &Need::NotesRefused(vec![point(1, 7)]));

    let work = ends_twice(&sent, &end(Settled::Changed("Renamed it.".into())));
    assert!(
        matches!(need(&work), Need::NoProgress { sign: Standstill::NothingChanged, open } if *open == [point(1, 7)]),
        "{:?}",
        work.hold
    );
    assert_eq!(work.refused_notes, []);
}

/// What it says about a note is no answer to the rest.
#[test]
fn an_order_beside_a_refused_note_still_needs_a_change() {
    let sent = wish(&clean_work(), send("Also for Visa", [7])).work;
    let sent = until(sent, Step::Fix);
    let refused = vec![reject(point(2, 7), WHY)];
    let end = StepEnd::Done(with_answers(last_files(&sent), refused));
    let work = super::support::send(&sent, &ends(&sent, end)).work;
    let Need::NoProgress { sign, open } = need(&work) else {
        panic!("{:?}", work.hold);
    };
    assert_eq!(*sign, Standstill::NothingChanged);
    assert!(matches!(&open[..], [Open::Wish { .. }]), "{open:?}");
    assert_eq!(work.refused_notes.len(), 1);
}

#[test]
fn a_note_that_the_user_leaves_is_settled() {
    let work = decide(&asked(), point(1, 7), false);
    assert_eq!((work.phase, &work.hold), (Phase::Checking, &None));
    assert_eq!(
        (&work.open[..], &work.refused_notes[..]),
        (&[][..], &[][..])
    );
    assert_eq!(work.left_over(), None);
    let described = told(&work, facts(&work)).work;
    assert_eq!(described.phase, Phase::Doing(Step::Describe));
}

#[test]
fn a_note_that_the_user_still_wants_goes_back_to_the_agent() {
    let work = decide(&asked(), point(1, 7), true);
    let wanted = Open::Noted {
        id: OrderId(1),
        note: Noted {
            is_wanted: true,
            // The fix of the other note is on GitHub since.
            may_not_fit: true,
            ..noted_at(7)
        },
    };
    assert_eq!((work.phase, work.round), (Phase::Doing(Step::Fix), 1));
    assert_eq!(work.open, std::slice::from_ref(&wanted));
    assert_eq!((&work.hold, &work.refused_notes[..]), (&None, &[][..]));

    let again = checking(end_fix(&work, vec![reject(wanted.clone(), WHY)]));
    assert_eq!(need(&again), &Need::NotesRefused(vec![wanted.clone()]));
    let done = checking(end_fix(&work, vec![change(&wanted)]));
    assert_eq!((done.hold, done.refused_notes), (None, vec![]));
}

/// The agent begins once with all of them.
#[test]
fn the_user_decides_about_one_note_after_the_other() {
    let both = || {
        let answers = vec![reject(point(1, 7), WHY), reject(point(2, 8), WHY)];
        checking(fixed(&[7, 8], answers))
    };
    for (first, second) in [(true, false), (false, true)] {
        let work = both();
        let half = decide(&work, point(1, 7), first);
        assert_eq!(need(&half), &Need::NotesRefused(vec![point(2, 8)]));
        assert_eq!((half.phase, half.since), (Phase::Checking, work.since));
        let all = decide(&half, point(2, 8), second);
        assert_eq!((all.phase, &all.hold), (Phase::Doing(Step::Fix), &None));
        assert_eq!(all.open.len(), 1, "{:?}", all.open);
    }
}

#[test]
fn going_on_decides_nothing_about_a_note() {
    let work = asked();
    assert_eq!(wish(&work, Wish::Go).work, work);
    assert_eq!(decide(&work, point(9, 7), false), work);
    let view = |hold: Option<Hold>| WorkView {
        hold,
        phase: Phase::Checking,
        ..crate::domain::samples::work_views().remove(0)
    };
    let view = view(work.hold);
    assert!(view.asks_to_settle() && !view.can_go_on());
}

/// The user can also tell the agent something else first.
#[test]
fn a_refused_note_is_asked_again_after_another_order() {
    let work = wish(&asked(), Wish::SendBack("Also for Visa".into())).work;
    assert_eq!((work.phase, &work.hold), (Phase::Doing(Step::Fix), &None));
    let orders: Vec<OrderId> = work.open.iter().filter_map(Open::order).collect();
    assert_eq!(orders, [OrderId(3)]);
    let work = checking(work);
    assert_eq!(need(&work), &Need::NotesRefused(vec![point(1, 7)]));
}

/// The step doesn't know of it, so its silence says nothing.
#[test]
fn a_note_that_came_later_is_not_refused() {
    let work = until(wish(&clean_work(), send("", [7])).work, Step::Fix);
    let paused = wish(&work, Wish::Pause).work;
    let work = wish(&paused, send("", [8])).work;
    let done = Yield::Files {
        tree: Tree("late".into()),
        answers: vec![change(&point(1, 7))],
        not_told: vec![],
        to_know: None,
    };
    let work = super::support::send(&work, &finds(&work, Found::Done(done))).work;
    assert_eq!(work.refused_notes, []);
    assert_eq!(work.open, [point(2, 8)]);
}

/// Whoever ends the work, or gives it to the team, has to know of it.
#[test]
fn a_refused_note_is_never_left_behind_in_silence() {
    let work = asked();
    let left = work.left_over().expect("a note");
    assert_eq!(left.orders, [point(1, 7)]);
    let dropped = wish(&work, Wish::Drop).work;
    assert_eq!(dropped.left_over().expect("a note").orders, [point(1, 7)]);

    let sent = |left| {
        let points = Vec::new();
        wish(&work, Wish::Sent(Told { left, points })).work
    };
    assert!(matches!(need(&sent(None)), Need::NotFinished { left, .. } if left.orders.len() == 1));
    let with_team = sent(Some(left));
    assert_eq!(with_team.phase, Phase::WithTeam);
    assert_eq!(with_team.left_over(), None);
}

#[test]
fn a_refused_note_on_what_the_team_has_is_a_question() {
    let work = wish(&clean_work(), Wish::Sent(Told::default())).work;
    let work = wish(&work, send("", [7])).work;
    let work = checking(end_fix(&work, vec![reject(point(1, 7), WHY)]));
    assert_eq!(need(&work), &Need::NotesRefused(vec![point(1, 7)]));
    let work = decide(&work, point(1, 7), false);
    let facts = Facts {
        pr: PrState::Ready,
        ..facts(&work)
    };
    assert_eq!(told(&work, facts).work.phase, Phase::WithTeam);
}

#[test]
fn a_refused_note_is_known_and_saved() {
    let work = asked();
    assert_eq!(work.new_notes(vec![noted_at(7)]), []);
    let text = serde_json::to_string(&work).expect("JSON");
    assert_eq!(Work::read(&work.place(), &text), work);

    // Its number must not go to something else that the user wants.
    let mut saved = serde_json::to_value(&work).expect("JSON");
    saved["refused_notes"][0]["id"] = 9_000.into();
    saved["next_order"] = "?".into();
    let read = Work::read(&work.place(), &saved.to_string());
    assert!(read.next_order > OrderId(9_000), "{read:?}");

    let mut saved = serde_json::to_value(&work).expect("JSON");
    saved["refused_notes"][0]["id"] = "?".into();
    let read = Work::read(&work.place(), &saved.to_string());
    assert!(read.has_lost, "{read:?}");
}

/// The tests are red without the note, and an agent that changes nothing about that would only
/// cost money.
#[test]
fn a_refused_note_answers_nothing_about_red_tests() {
    let work = wish(&clean_work(), send("", [7])).work;
    let work = until(work, Step::Fix);
    let files = with_answers(last_files(&work), vec![reject(point(1, 7), WHY)]);
    let mut work = super::support::send(&work, &ends(&work, StepEnd::Done(files))).work;
    let mut repairs = 0;
    while work.hold.is_none() {
        let tree = last_files(&work);
        let event = match work.step.as_ref().map(|record| record.step) {
            Some(Step::Fix) => {
                repairs += 1;
                ends(&work, StepEnd::Done(with_answers(tree, Vec::new())))
            }
            Some(Step::Test) => {
                let passed = false;
                ends(&work, StepEnd::Done(Yield::Tested { tree, passed }))
            }
            _ => well(&work),
        };
        work = super::support::send(&work, &event).work;
        assert!(repairs < 5, "{work:?}");
    }
    // It was sent on once.
    assert_eq!(repairs, 2);
    let sign = Standstill::NothingChanged;
    assert!(
        matches!(need(&work), Need::NoProgress { sign: seen, .. } if *seen == sign),
        "{work:?}"
    );
}

#[test]
fn only_notes_count_as_done_notes() {
    let work = checking(wish(&clean_work(), send("Also for Visa", [7])).work);
    assert_eq!(work.done_notes, [OrderId(2)]);
}

/// The list of all notes shows only the newest, so nobody needs the number of an older one.
#[test]
fn a_note_counts_as_done_once_it_is_pushed() {
    let work = wish(&clean_work(), send("Also for Visa", 1..=30)).work;
    let mut work = until(work, Step::Push);
    assert_eq!(work.done_notes, []);
    // The user has wanted an older one all the same, so it is done after a newer one.
    work.done_notes = vec![OrderId(1), OrderId(40)];
    let work = checking(work);
    let newest: Vec<OrderId> = (3..=31).chain([40]).map(OrderId).collect();
    assert_eq!(work.done_notes, newest);
    let text = serde_json::to_string(&work).expect("JSON");
    assert_eq!(Work::read(&work.place(), &text), work);
}
