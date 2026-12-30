//! An agent looks for a place that is worth tidying up, and there can be none.

use uuid::Uuid;

use super::files_tests::orders;
use super::support::*;
use crate::domain::work::*;
use crate::domain::{OwnTaskKind, StoryKey};

fn planning(story: StoryKey) -> Work {
    until(Work { story, ..queued() }, Step::Plan)
}

fn tidying() -> Work {
    until(new_tidy_up(), Step::Plan)
}

fn finds_nothing(work: &Work) -> Next {
    let nothing = Yield::NothingToTidy("Each file is short".into());
    send(work, &ends(work, StepEnd::Done(nothing)))
}

#[test]
fn nothing_worth_it_makes_no_pull_request() {
    let next = finds_nothing(&tidying());

    assert_eq!(next.work.phase, Phase::Dropped);
    assert_eq!((&next.work.hold, &next.work.step), (&None, &None));
    assert_eq!((next.order, next.work.pr), (None, None));
}

#[test]
fn a_place_that_is_worth_it_is_tidied_up() {
    let work = tidying();
    let next = send(&work, &well(&work));
    assert_eq!(next.work.phase, Phase::Doing(Step::Build));
}

/// Somebody has written it because they want it.
#[test]
fn a_story_or_a_rule_is_never_worth_nothing() {
    for story in [queued().story, OwnTaskKind::Rule.key(Uuid::from_u128(1))] {
        let next = finds_nothing(&planning(story));
        assert_eq!(need(&next.work), &Need::StepUnclear(Step::Plan));
    }
}

/// The agent didn't know of it when it looked.
#[test]
fn what_the_user_has_said_meanwhile_is_not_thrown_away() {
    let paused = wish(&tidying(), Wish::Pause).work;
    let work = orders(&paused, "Look at the sums");

    let next = finds_nothing(&work);

    assert_eq!(next.work.phase, Phase::Doing(Step::Plan));
    let again = until(next.work, Step::Plan);
    let told = &again.step.as_ref().expect("a plan").before.told;
    assert_eq!(*told, [order(1, "Look at the sums")]);
    // Their order would be gone without a word.
    let need = need(&finds_nothing(&again).work).clone();
    assert_eq!(need, Need::GaveUp("Each file is short".into()));
}

/// Before the first push, when its commit is looked at.
fn inspecting() -> Work {
    until(tidying(), Step::Inspect)
}

fn says(work: &Work, result: Yield) -> Next {
    send(work, &ends(work, StepEnd::Done(result)))
}

fn no_tidy_up() -> Yield {
    Yield::NoTidyUp("a test is changed: a.rs".into())
}

#[test]
fn an_agent_is_asked_once_to_take_less() {
    let next = says(&inspecting(), Yield::TooMuchTidied);
    assert_eq!(next.work.phase, Phase::Doing(Step::Build));
    assert_eq!(next.work.tidying.less, TakeLess::Due);
    // The next one after it has something else to do, such as red tests.
    let again = until(next.work, Step::Test);
    assert_eq!(again.tidying.less, TakeLess::Done);

    let again = until(again, Step::Inspect);
    let small = says(&again, Yield::Inspected(Vec::new()));
    assert_eq!(small.work.phase, Phase::Doing(Step::Push));
    let next = says(&again, Yield::TooMuchTidied);
    assert_eq!(next.work.phase, Phase::Dropped);
    assert_eq!((next.work.hold, next.work.pushed), (None, None));
}

#[test]
fn an_unchanged_reduction_still_goes_back_to_inspection() {
    let reduction = says(&inspecting(), Yield::TooMuchTidied);
    let build = until(reduction.work, Step::Build);
    let Event::Ended { step, end, .. } = ends(&build, StepEnd::Done(files(last_files(&build))))
    else {
        unreachable!("a build has ended");
    };
    let event = Event::Ended {
        step,
        end,
        spent: Spent {
            seconds: 1,
            ..Spent::NO_AGENT
        },
    };

    let testing = send(&build, &event).work;
    assert_eq!(testing.phase, Phase::Doing(Step::Test));
    assert_eq!(testing.tidying.less, TakeLess::Done);
    let inspect = until(testing, Step::Inspect);
    assert_eq!(says(&inspect, no_tidy_up()).work.phase, Phase::Dropped);
}

#[test]
fn what_is_no_tidy_up_is_thrown_away_at_once() {
    let next = says(&inspecting(), no_tidy_up());
    assert_eq!(next.work.phase, Phase::Dropped);
    assert_eq!((next.work.hold, next.work.pushed), (None, None));
}

/// Its pull request is there, so people decide about it.
#[test]
fn a_story_and_a_pushed_tidy_up_are_never_thrown_away() {
    let story = until(queued(), Step::Inspect);
    let pushed = checking(tidying());
    let pushed = until(orders(&pushed, "Look at the sums"), Step::Inspect);
    for work in [story, pushed] {
        for result in [Yield::TooMuchTidied, no_tidy_up()] {
            let next = says(&work, result);
            assert_eq!(need(&next.work), &Need::StepUnclear(Step::Inspect));
        }
    }
}

fn is_no_tidy_up() -> Need {
    Need::NoTidyUp("a test is changed: a.rs".into())
}

/// An agent has done it already, or none was told yet.
#[test]
fn a_tidy_up_that_the_user_works_on_is_a_question() {
    for (step, done) in [(Step::Plan, 1), (Step::Build, 0)] {
        let paused = wish(&until(tidying(), step), Wish::Pause).work;
        let work = until(orders(&paused, "Look at the sums"), Step::Inspect);
        assert_eq!((work.carried_out.len(), work.open.len()), (done, 1 - done));

        assert_eq!(need(&says(&work, no_tidy_up()).work), &is_no_tidy_up());
    }
}

/// They had the folder while the tests ran, and gave it back.
fn changed_by_hand() -> Work {
    let theirs = wish(&until(tidying(), Step::Test), Wish::TakeOver).work;
    let theirs = send(&theirs, &ends(&theirs, StepEnd::Stopped)).work;
    wish(&theirs, gives_back(Tree("by hand".into()))).work
}

#[test]
fn what_the_user_has_changed_by_hand_is_not_thrown_away() {
    let work = until(changed_by_hand(), Step::Inspect);
    assert_eq!(need(&says(&work, no_tidy_up()).work), &is_no_tidy_up());
    // No agent takes anything back either, since it could be theirs.
    let too_much = Need::NoTidyUp("the change is too large".into());
    assert_eq!(need(&says(&work, Yield::TooMuchTidied).work), &too_much);
}

/// The agent can't tell any more what is its own.
#[test]
fn once_the_user_had_the_folder_no_agent_takes_less() {
    let less = until(says(&inspecting(), Yield::TooMuchTidied).work, Step::Build);
    let theirs = wish(&less, Wish::TakeOver).work;
    let theirs = send(&theirs, &ends(&theirs, StepEnd::Stopped)).work;
    let back = wish(&theirs, gives_back(Tree("by hand".into()))).work;
    assert_eq!(back.tidying.less, TakeLess::Done);
}

/// Whoever only takes something back doesn't do what the user wants.
#[test]
fn an_order_comes_before_taking_less() {
    let due = says(&inspecting(), Yield::TooMuchTidied).work;
    let running = until(due.clone(), Step::Build);
    let stopped = wish(&running, Wish::Pause).work;
    let stopped = send(&stopped, &ends(&stopped, StepEnd::Stopped)).work;
    for paused in [wish(&due, Wish::Pause).work, stopped] {
        assert_eq!(wish(&paused, Wish::Go).work.tidying.less, TakeLess::Due);

        let ordered = orders(&paused, "Join all sums");

        assert_eq!(ordered.tidying.less, TakeLess::Done);
        assert_eq!(ordered.phase, Phase::Doing(Step::Build));
        assert_eq!(ordered.open.len(), 1);
    }
}

#[test]
fn the_user_can_want_more_than_a_tidy_up() {
    let asked = says(&until(changed_by_hand(), Step::Inspect), no_tidy_up()).work;
    assert!(!asked.tidying.is_wanted);

    let wanted = wish(&asked, Wish::Go).work;

    assert!(wanted.tidying.is_wanted);
    // Weakened checks are another question.
    assert_eq!(wanted.phase, Phase::Doing(Step::Inspect));
    let weak = says(&until(wanted, Step::Inspect), weakened()).work;
    assert!(matches!(weak.hold, Some(Hold::Weakened(_))));
}

fn weakened() -> Yield {
    Yield::Inspected(vec![WeakId("a".into())])
}

type Trouble = fn(&Work) -> Next;

/// What can stop a work before its first push, each from the step in which it happens.
fn troubles() -> Vec<(Step, Trouble)> {
    fn ended(work: &Work, end: StepEnd) -> Next {
        send(work, &ends(work, end))
    }
    fn failed(again: bool) -> StepEnd {
        let why = "no".into();
        StepEnd::Failed { why, again }
    }
    /// As often as it may.
    fn tries(work: &Work, step: Step, end: &StepEnd) -> Next {
        let work = until(ended(work, end.clone()).work, step);
        let work = until(ended(&work, end.clone()).work, step);
        ended(&work, end.clone())
    }
    vec![
        (Step::Folder, |work| ended(work, failed(false))),
        (Step::Readiness, |work| {
            says(work, Yield::NotJudged("no".into()))
        }),
        (Step::Plan, |work| {
            ended(work, StepEnd::GaveUp("Which sums?".into()))
        }),
        (Step::Plan, |work| {
            ended(work, StepEnd::Login("log in".into()))
        }),
        (Step::Plan, |work| {
            ended(work, StepEnd::Limit(LimitKind::Time))
        }),
        (Step::Plan, |work| says(work, Yield::Nothing)),
        (Step::Build, |work| tries(work, Step::Build, &failed(true))),
        (Step::Build, |work| {
            ended(work, StepEnd::GaveUp("no".into()))
        }),
        (Step::Build, |work| {
            let none = says(work, files(last_files(work))).work;
            let none = until(none, Step::Commit);
            says(&none, Yield::Commit(None))
        }),
        (Step::Test, |work| {
            let red = |work: &Work| {
                let tree = last_files(work);
                let passed = false;
                says(work, Yield::Tested { tree, passed }).work
            };
            let work = until(red(work), Step::Test);
            let work = until(red(&work), Step::Test);
            let tree = last_files(&work);
            let passed = false;
            says(&work, Yield::Tested { tree, passed })
        }),
        (Step::Inspect, |work| says(work, weakened())),
        (Step::Push, |work| ended(work, failed(false))),
    ]
}

/// Decided by the user with the setting: no question in the middle of the night.
#[test]
fn where_a_story_asks_a_tidy_up_is_dropped() {
    for (nth, (step, trouble)) in troubles().into_iter().enumerate() {
        let story = trouble(&until(queued(), step)).work;
        let asked = story.hold.expect("a question");
        let own = OwnTaskKind::Rule.key(Uuid::from_u128(1));
        let rule = Work {
            story: own,
            ..queued()
        };
        let rule = trouble(&until(rule, step)).work;
        assert_eq!(rule.hold.as_ref(), Some(&asked), "{nth}");

        let next = trouble(&until(new_tidy_up(), step));

        assert_eq!(next.work.phase, Phase::Dropped, "{nth}: {asked:?}");
        assert_eq!((&next.work.hold, &next.work.pushed), (&None, &None));
        assert_eq!(next.work.tidying.dropped_for, Some(asked));
    }
}

pub fn new_tidy_up() -> Work {
    let story = OwnTaskKind::TidyUp.key(Uuid::from_u128(1));
    Work { story, ..queued() }
}

#[test]
fn once_the_user_has_a_say_it_asks_as_any_other() {
    for (nth, (step, trouble)) in troubles().into_iter().enumerate().skip(1) {
        let mut work = until(new_tidy_up(), step);
        work.tidying.has_say = true;
        let next = trouble(&work).work;
        let story = trouble(&until(queued(), step)).work;
        assert_eq!((next.hold, next.phase), (story.hold, story.phase), "{nth}");
    }
}

#[test]
fn a_tidy_up_that_takes_all_or_nothing_back_is_dropped() {
    let less = until(says(&inspecting(), Yield::TooMuchTidied).work, Step::Build);
    let gave_up = StepEnd::GaveUp("All of it belongs together".into());
    for next in [
        says(&less, files(Tree("start".into()))),
        send(&less, &ends(&less, gave_up)),
    ] {
        assert_eq!(next.work.phase, Phase::Dropped);
        assert!(next.work.tidying.dropped_for.is_some());
    }
}

/// People can see it on GitHub.
#[test]
fn a_tidy_up_that_may_be_on_github_asks_as_usual() {
    let gave_up = StepEnd::GaveUp("no".into());
    let fix = until(
        orders(&checking(new_tidy_up()), "Look at the sums"),
        Step::Fix,
    );
    let mut fix = fix;
    fix.tidying.has_say = false;
    let next = send(&fix, &ends(&fix, gave_up.clone())).work;
    assert_eq!(need(&next), &Need::GaveUp("no".into()));

    let push = until(new_tidy_up(), Step::Push);
    let push = send(&push, &finds(&push, Found::NotDone)).work;
    assert!(push.is_pushing());
    let step = push.step.as_ref().expect("a push").id;
    let found = Found::Failed {
        why: "no network".into(),
        again: false,
    };
    let spent = None;
    let next = send(&push, &Event::Found { step, found, spent }).work;
    assert!(matches!(next.hold, Some(Hold::Needs(_))), "{next:?}");
}

/// Somebody can have built on our commit right after the push.
#[test]
fn a_foreign_commit_is_a_question_once_a_push_has_begun() {
    let foreign = |work: &Work| send(work, &finds(work, Found::ForeignCommit)).work;
    let push = until(new_tidy_up(), Step::Push);
    // The branch of that name is only theirs.
    assert_eq!(foreign(&push).phase, Phase::Dropped);

    let pushing = send(&push, &finds(&push, Found::NotDone)).work;
    assert!(pushing.is_pushing());
    let asked = foreign(&pushing);
    assert_eq!(need(&asked), &Need::ForeignCommit);
    // No push is under way any more, and it still counts.
    assert!(!asked.is_pushing() && !asked.asks_nobody());

    let paused = wish(&pushing, Wish::Pause).work;
    let gone_on = foreign(&wish(&paused, Wish::Go).work);
    assert_eq!(need(&gone_on), &Need::ForeignCommit);

    let story = until(queued(), Step::Push);
    let story = send(&story, &finds(&story, Found::NotDone)).work;
    assert_eq!(foreign(&story).tidying, Tidying::default());
}

/// It is a wish of the user and no trouble, and all of it is paid for.
#[test]
fn a_tidy_up_waits_for_a_yes_to_the_push() {
    let rules = LoopRules {
        ask_before_push: true,
        ..LoopRules::default()
    };
    let work = inspecting();
    let small = ends(&work, StepEnd::Done(Yield::Inspected(Vec::new())));
    let next = next(&work, &small, &rules, now());
    assert_eq!(next.work.hold, Some(Hold::AskPush));
    let _ = wish(&next.work, Wish::Go);
}

#[test]
fn each_word_of_the_user_counts_but_no_pause() {
    let work = until(new_tidy_up(), Step::Build);
    let paused = wish(&work, Wish::Pause).work;
    let gone_on = wish(&paused, Wish::Go).work;
    // It has no question that this could answer.
    let ignored = wish(&work, Wish::Accept(vec![WeakId("a".into())])).work;
    assert_eq!(ignored, work);
    for work in [&paused, &gone_on] {
        assert!(!work.tidying.has_say);
    }
    let theirs = wish(&work, Wish::TakeOver).work;
    for work in [&orders(&paused, "Look at the sums"), &theirs] {
        assert!(work.tidying.has_say);
        assert!(!work.asks_nobody());
    }
    // Nobody needs that for a story.
    let story = until(queued(), Step::Build);
    let paused = wish(&story, Wish::Pause).work;
    let story = orders(&paused, "Look at the sums");
    assert_eq!(story.tidying, Tidying::default());
}

#[test]
fn if_nobody_knows_whether_the_user_had_a_say_they_did() {
    let work = until(new_tidy_up(), Step::Build);
    let mut saved = serde_json::to_value(&work).expect("write");
    assert_eq!(saved.get("tidying"), None);
    saved["tidying"] = serde_json::json!([[null]]);
    let read = Work::read(&work.place(), &saved.to_string());
    assert_eq!(need(&read), &Need::NotReadable(vec!["tidying".into()]));
    assert!(read.tidying.has_say && !read.asks_nobody());
    // Counts that are lost say nothing about it, and nobody has to take less for them.
    saved.as_object_mut().expect("fields").remove("tidying");
    saved["counts"] = serde_json::json!("lost");
    let read = Work::read(&work.place(), &saved.to_string());
    assert_eq!(read.tidying, Tidying::default());
}
