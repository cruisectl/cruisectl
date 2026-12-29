//! The user has the work of an agent wait, goes on with it by hand, and gives it back.

use std::path::PathBuf;

use crossterm::event::KeyCode;
use cruisectl::domain::work::{
    CopilotPart, CopilotView, Hold, Need, PartState, Phase, Step, UserWish, WorkPage, WorkRequest,
    WorkView,
};
use cruisectl::domain::{Snapshot, StoryKey};
use cruisectl::protocol::ToEngine;
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::support::*;
use super::works_support::*;

const FOLDER: &str = "/home/alex/work/feat-PAY-155";

fn told(what: UserWish) -> WorkRequest {
    WorkRequest::Tell {
        work: id(1),
        seen: ago(9),
        what,
    }
}

fn work(change: impl FnOnce(&mut WorkView)) -> Snapshot {
    one(|x| {
        x.since = ago(9);
        change(x);
    })
}

fn held(hold: Hold) -> Snapshot {
    work(|x| x.hold = Some(hold))
}

fn opened(s: Snapshot) -> Ui {
    let mut ui = open_work(s, red_page());
    ui.size = (120, 60);
    ui
}

/// The list of works, with the cursor on the only one.
fn listed(s: Snapshot) -> Ui {
    let mut ui = Ui::showing(s);
    ui.size = (120, 30);
    ui.command(":queue");
    ui
}

fn shell_in(effects: &[Effect]) -> Option<PathBuf> {
    effects.iter().find_map(|effect| match effect {
        Effect::Send(ToEngine::StartShell { folder, .. }) => Some(folder.clone()),
        _ => None,
    })
}

/// `a` takes it back, so nobody has to say yes first.
#[test]
fn a_work_is_paused_at_once() {
    for open in [opened, listed] {
        let mut ui = open(work(|_| {}));
        assert!(hints(&ui).contains("P Pause"), "{}", hints(&ui));
        let (_, request) = asked_once(&ui.keys("P"));
        assert_eq!(request, told(UserWish::Pause));

        let mut ui = open(work(|_| {}));
        let (_, request) = asked_once(&ui.click("P Pause"));
        assert_eq!(request, told(UserWish::Pause));
    }
}

#[test]
fn a_work_that_waits_to_begin_can_be_paused_too() {
    let mut ui = listed(work(|x| x.phase = Phase::Queued));
    let (_, request) = asked_once(&ui.keys("P"));
    assert_eq!(request, told(UserWish::Pause));
}

#[test]
fn where_nothing_can_be_paused_the_key_says_why() {
    let cases = [
        (held(Hold::Paused), "It is paused already. a lets it go on."),
        (held(Hold::TakenOver), "You have taken over."),
        (held(asks_about_tests()), "It waits for you already."),
        (work(|x| x.phase = Phase::Clean), "Nothing runs here"),
        (work(|x| x.phase = Phase::WithTeam), "Nothing runs here"),
        (work(|x| x.phase = Phase::Merged), "This work is over."),
    ];
    for (s, why) in cases {
        for open in [opened, listed] {
            let mut ui = open(s.clone());
            assert!(!hints(&ui).contains("P Pause"), "{}", hints(&ui));
            assert_eq!(asked_for(&ui.keys("P")), [], "{why}");
            assert!(ui.bottom().contains(why), "{why}\n{}", ui.text());
        }
    }
}

#[test]
fn a_work_is_taken_over_only_after_a_yes() {
    let mut ui = opened(work(|x| x.step = Some(Step::Build)));
    assert!(hints(&ui).contains("t Take over"), "{}", hints(&ui));
    assert_eq!(asked_for(&ui.click("t Take over")), []);
    let text = question(&ui);
    for part in [
        "Take over PAY-155 in shop/billing-api?",
        "The step that runs is cut short. What it has changed so far stays in the work folder.",
        "The agent does nothing more here until you hand it back.",
        &format!("The work folder is {FOLDER}"),
        "Add commits there if you like, but don't amend, rebase or remove those that are there.",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert_eq!(asked_for(&ui.keys("n")), []);
    ui.keys("t");
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(UserWish::TakeOver));
}

/// These agents may only read.
#[test]
fn a_step_that_changes_no_file_leaves_nothing_there() {
    let mut ui = opened(work(|x| x.step = Some(Step::Review)));
    ui.keys("t");
    let text = question(&ui);
    assert!(text.contains("The step that runs is cut short."), "{text}");
    assert!(!text.contains("changed so far"), "{text}");
}

/// Only a program that we can stop is cut short.
#[test]
fn a_step_that_may_still_arrive_is_not_called_cut_short() {
    let push = "The push that runs may still go out.";
    let rest = "The step that runs may still come to its end.";
    let cases = [
        (Step::Push, push),
        (Step::Commit, rest),
        (Step::Inspect, rest),
        (Step::MergeMain, rest),
        (Step::Open, rest),
        (Step::AskCopilot, rest),
        (Step::Describe, rest),
        (Step::Rerun { run: 5, attempt: 1 }, rest),
    ];
    for (step, says) in cases {
        let mut ui = opened(work(|x| x.step = Some(step)));
        ui.keys("t");
        let text = question(&ui);
        assert!(text.contains(says), "{step:?}\n{text}");
        assert!(!text.contains("cut short"), "{step:?}\n{text}");
    }
    for step in [Step::Plan, Step::Test, Step::Fix] {
        let mut ui = opened(work(|x| x.step = Some(step)));
        ui.keys("t");
        assert!(question(&ui).contains("cut short"), "{step:?}");
    }
}

/// Git says nothing about a merge there.
#[test]
fn the_page_explains_the_marks_of_our_own_merge() {
    let with = |hold| {
        opened(work(|x| {
            x.hold = hold;
            x.conflict = vec!["src/a.rs".into(), "src/\u{202e}b.rs".into()];
        }))
    };
    let ui = with(Some(Hold::TakenOver));
    let text = "cruisectl was merging the main branch. Solve the marks of the conflict in \
                src/a.rs, src/b.rs, if there are any left.";
    let shown = ui.text().split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(shown.contains(text), "{shown}");
    let ui = opened(held(Hold::TakenOver));
    assert!(!ui.shows("was merging"), "{}", ui.text());
}

/// Nothing is cut short then.
#[test]
fn a_question_can_be_answered_by_taking_over() {
    let mut ui = opened(held(asks_about_tests()));
    ui.keys("t");
    let text = question(&ui);
    assert!(!text.contains("cut short"), "{text}");
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(UserWish::TakeOver));
}

/// The list doesn't look for the folder, and a page can lack it.
#[test]
fn a_work_folder_that_nobody_has_seen_is_not_called_gone() {
    let mut ui = listed(work(|_| {}));
    ui.keys("t");
    let text = question(&ui);
    assert!(
        text.contains("Its page says where the work folder is."),
        "{text}"
    );

    let unread = WorkPage {
        is_folder_unread: true,
        ..WorkPage::default()
    };
    for (page, says) in [
        (unread, "Nobody could look for its work folder."),
        (WorkPage::default(), "It has no work folder."),
    ] {
        let mut ui = open_work(work(|_| {}), page);
        ui.keys("t");
        let text = question(&ui);
        assert!(text.contains(says), "{says}\n{text}");
    }
}

#[test]
fn where_nothing_can_be_taken_over_the_key_says_why() {
    let cases = [
        (work(|x| x.phase = Phase::Queued), "There is no work folder"),
        (
            work(|x| x.phase = Phase::Doing(Step::Folder)),
            "There is no work folder",
        ),
        (work(|x| x.phase = Phase::Merged), "This work is over."),
        (work(|x| x.phase = Phase::Dropped), "This work is over."),
    ];
    for (s, why) in cases {
        for open in [opened, listed] {
            let mut ui = open(s.clone());
            assert!(!hints(&ui).contains("Take over"), "{}", hints(&ui));
            assert_eq!(asked_for(&ui.keys("t")), [], "{why}");
            assert!(!ui.shows("Please confirm"), "{why}\n{}", ui.text());
            assert!(ui.bottom().contains(why), "{why}\n{}", ui.text());
        }
    }
}

/// It asks no agent, no Copilot and nobody else before its parts are merged.
#[test]
fn a_split_work_says_what_it_waits_for_at_each_key() {
    let waits = "This work was split, so it only waits until its parts are merged.";
    let paused = "This work was split, and it is paused. Go on with it or drop it.";
    let asks = "This work was split, and it asks you something first.";
    let unread = Hold::Needs(Need::NotReadable(vec!["pull request".into()]));
    for (state, hold, why) in [
        (PartState::Open, None, waits),
        (PartState::Open, Some(Hold::Paused), paused),
        (PartState::Dropped, None, asks),
        (PartState::Open, Some(unread), asks),
    ] {
        for phase in [Phase::Checking, Phase::Doing(Step::Test)] {
            for open in [opened, listed] {
                let mut ui = open(work(|x| {
                    x.phase = phase;
                    x.hold = hold.clone();
                    x.copilot = Some(CopilotView {
                        part: CopilotPart::Asks,
                        is_question: false,
                        can_ask: false,
                        can_skip: false,
                    });
                    splits(x, state);
                }));
                for hint in ["Take over", "Answer"] {
                    assert!(!hints(&ui).contains(hint), "{}", hints(&ui));
                }
                // Take over, answer, and Copilot with and without a review.
                for key in ["t", "C", "r", "A"] {
                    assert_eq!(asked_for(&ui.keys(key)), [], "{key}");
                    assert!(!ui.shows("Please confirm"), "{key}\n{}", ui.text());
                    assert!(ui.bottom().contains(why), "{key}: {why}\n{}", ui.text());
                }
            }
        }
    }
}

#[test]
fn what_was_taken_over_is_handed_back_after_a_yes() {
    for open in [opened, listed] {
        let mut ui = open(held(Hold::TakenOver));
        assert!(hints(&ui).contains("t Hand back"), "{}", hints(&ui));
        assert_eq!(asked_for(&ui.click("t Hand back")), []);
        let text = question(&ui);
        for part in [
            "Hand PAY-155 in shop/billing-api back?",
            "Save and close what you have open in the work folder first",
            "tests and commits all that is in the work folder now",
            "Files that look like a key or a login are left out.",
            "up to the push and the reviews",
            "The agent doesn't go on with its plan.",
        ] {
            assert!(text.contains(part), "{part}\n{text}");
        }
        let (_, request) = asked_once(&ui.keys("y"));
        assert_eq!(request, told(UserWish::HandBack));
    }
}

/// The tests and a commit come only after an agent has built it.
#[test]
fn a_story_that_nobody_has_built_yet_is_handed_back_for_its_setup() {
    let mut ui = opened(work(|x| {
        x.hold = Some(Hold::TakenOver);
        x.phase = Phase::Doing(Step::Prepare);
    }));
    ui.keys("t");
    let text = question(&ui);
    for part in [
        "Save and close what you have open in the work folder first",
        "No agent has worked there yet. cruisectl gets the work folder ready with your setup first.",
        "Then an agent plans and builds the story, with all that is in the folder now.",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(!text.contains("tests and commits"), "{text}");
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(UserWish::HandBack));
}

/// Whoever is told to hand it back has to know how.
#[test]
fn the_keys_for_the_agent_name_the_way_back() {
    for key in ["a", "C", "P"] {
        let mut ui = opened(held(Hold::TakenOver));
        assert_eq!(asked_for(&ui.keys(key)), []);
        assert!(
            ui.bottom().contains("t hands it back to the agent."),
            "{key}\n{}",
            ui.text()
        );
    }
}

/// The agent may still write its last file.
#[test]
fn it_says_so_until_the_last_step_has_left_the_folder() {
    let ending = |step| {
        work(|x| {
            x.hold = Some(Hold::TakenOver);
            x.step = step;
        })
    };
    let still = "Its last step is still ending. Wait with your changes until this line is gone.";
    let mut ui = opened(ending(Some(Step::Build)));
    assert!(ui.shows(still), "{}", ui.text());
    assert_eq!(shell_in(&ui.keys("S")), None);
    assert!(ui.bottom().contains("still ending"), "{}", ui.text());
    let ui = opened(ending(None));
    assert!(!ui.shows("still ending"), "{}", ui.text());
}

#[test]
fn a_shell_opens_in_the_folder_that_was_taken_over() {
    let mut ui = opened(held(Hold::TakenOver));
    assert!(hints(&ui).contains("S Shell there"), "{}", hints(&ui));
    assert_eq!(shell_in(&ui.keys("S")), Some(FOLDER.into()));
    // An agent works there otherwise.
    for s in [work(|_| {}), held(Hold::Paused)] {
        let mut ui = opened(s);
        assert!(!hints(&ui).contains("S Shell"), "{}", hints(&ui));
        assert_ne!(shell_in(&ui.keys("S")), Some(FOLDER.into()));
    }
}

/// Without this, a key would be for the work above it.
#[test]
fn at_the_terminals_below_a_work_the_keys_do_nothing() {
    let mut s = work(|_| {});
    let mut session = real_snapshot().sessions[0].clone();
    session.story = StoryKey("PAY-155".into());
    session.repo = "shop/billing-api".into();
    s.sessions = vec![session];
    let mut ui = opened(s);
    ui.keys("G");
    for key in ["P", "t"] {
        assert_eq!(asked_for(&ui.keys(key)), []);
        assert!(!ui.shows("Please confirm"), "{key}\n{}", ui.text());
        ui.key(KeyCode::Esc);
        ui.keys("3G");
    }
}

#[test]
fn elsewhere_the_keys_say_where_to_use_them() {
    for key in ["P", "t"] {
        let mut ui = Ui::demo();
        ui.command(":board");
        assert_eq!(asked_for(&ui.keys(key)), []);
        let text = "Use this on the work of an agent, in :queue.";
        assert!(ui.bottom().contains(text), "{key}\n{}", ui.text());
    }
}

/// Whoever answers in the list has to open the work first.
#[test]
fn a_narrow_list_still_shows_how_to_open_a_work() {
    let mut ui = listed(held(asks_about_tests()));
    ui.size = (80, 24);
    assert!(hints(&ui).contains(" Enter "), "{}", hints(&ui));
}

#[test]
fn how_a_work_with_the_user_looks() {
    for (width, height) in [(80, 24), (160, 45)] {
        let mut ui = opened(held(Hold::TakenOver));
        ui.size = (width, height);
        insta::assert_snapshot!(format!("taken_over_{width}x{height}"), ui.text());
        ui.keys("t");
        insta::assert_snapshot!(format!("hand_back_{width}x{height}"), ui.text());
    }
    let mut ui = opened(work(|x| x.step = Some(Step::Build)));
    ui.size = (80, 24);
    ui.keys("t");
    insta::assert_snapshot!("take_over_80x24", ui.text());
}

/// One that an agent builds, and one below it in another repo that the user has.
fn two_works() -> Ui {
    let mut s = work(|_| {});
    let mut other = works_in(&mut s)[0].clone();
    other.id = id(2);
    other.repo = "shop/web".into();
    works_in(&mut s).push(other);
    let mut ui = opened(s);
    tell_page(&mut ui, Ok(red_page()));
    ui.size = (200, 90);
    ui
}

/// The cursor can be on another one by then, which nobody has seen yet.
#[test]
fn a_click_is_for_the_work_that_the_user_saw() {
    for offer in ["P Pause", "t Take over"] {
        let mut ui = two_works();
        let place = ui.place_of(offer);
        ui.buffer();
        ui.blind_key(KeyCode::Char('G'));
        assert_eq!(asked_for(&ui.blind_mouse(LEFT, place, 5_000)), []);
        assert!(!ui.shows("Please confirm"), "{}", ui.text());

        let mut effects = ui.click(offer);
        effects.extend(ui.keys("y"));
        let (_, request) = asked_once(&effects);
        let WorkRequest::Tell { work, .. } = request else {
            panic!("{request:?}");
        };
        assert_eq!(work, id(2));
    }
}

#[test]
fn a_right_click_offers_the_same() {
    let mut ui = listed(work(|_| {}));
    ui.right_click("PAY-155");
    assert!(ui.shows("Pause"), "{}", ui.text());
    ui.click("Take over");
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(UserWish::TakeOver));
}

#[test]
fn without_an_engine_nothing_is_sent() {
    let sent = |s: Snapshot, keys: [&str; 2]| {
        let mut ui = opened(s);
        ui.app.on_disconnect();
        let mut effects = Vec::new();
        for key in keys {
            effects.extend(ui.keys(key));
        }
        assert!(ui.bottom().contains("engine"), "{keys:?}\n{}", ui.text());
        (asked_for(&effects).len(), shell_in(&effects))
    };
    assert_eq!(sent(work(|_| {}), ["P", ""]), (0, None));
    assert_eq!(sent(work(|_| {}), ["t", "y"]), (0, None));
    assert_eq!(sent(held(Hold::TakenOver), ["t", "y"]), (0, None));
    assert_eq!(sent(held(Hold::TakenOver), ["S", ""]), (0, None));

    let mut ui = opened(held(Hold::TakenOver));
    ui.app.on_disconnect();
    ui.keys("S");
    assert!(ui.shows(FOLDER), "the page stays\n{}", ui.text());
}

/// It doesn't know where the folder is, and says so only where that helps.
#[test]
fn in_the_list_the_key_for_a_shell_means_any_shell() {
    let mut ui = listed(held(Hold::TakenOver));
    assert!(!hints(&ui).contains("S Shell"), "{}", hints(&ui));
    let folder = shell_in(&ui.keys("S"));
    assert!(folder.is_some(), "{}", ui.text());
    assert_ne!(folder, Some(FOLDER.into()));
}

#[test]
fn a_shell_needs_a_folder_that_somebody_has_seen() {
    let unread = WorkPage {
        is_folder_unread: true,
        ..WorkPage::default()
    };
    for (page, why) in [
        (unread, "Nobody could look for its work folder."),
        (WorkPage::default(), "It has no work folder."),
    ] {
        let mut ui = open_work(held(Hold::TakenOver), page);
        assert_eq!(shell_in(&ui.keys("S")), None);
        assert!(ui.bottom().contains(why), "{why}\n{}", ui.text());
    }
    let mut ui = detail(held(Hold::TakenOver), story(155));
    ui.keys("3");
    assert_eq!(shell_in(&ui.keys("S")), None);
    assert!(ui.bottom().contains("isn't there yet"), "{}", ui.text());
}

#[test]
fn where_no_work_is_the_keys_say_so() {
    let mut s = work(|_| {});
    works_in(&mut s).clear();
    for key in ["P", "t"] {
        let mut ui = listed(s.clone());
        assert_eq!(asked_for(&ui.keys(key)), []);
        let why = "Nothing is here that you could pause or take over.";
        assert!(ui.bottom().contains(why), "{key}\n{}", ui.text());
    }
}
