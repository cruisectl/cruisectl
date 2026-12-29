//! Files in which a merge may lack something of the main branch.

use crossterm::event::KeyCode;
use cruisectl::domain::work::{
    AskedLoss, Hold, LeftWithout, LossNow, LostChange, LostFile, LostId, LostPlace, LostSeal,
    LostWhat, Need, Phase, Step, Unsettled, UserWish, WorkPage,
};
use cruisectl::domain::{Sha, Snapshot};
use cruisectl::protocol::ActionOutcome;

use super::detail_support::show;
use super::settling::{all_of, asking, look_again, no_second_click_is_a_yes, page, settling, told};
use super::support::*;
use super::works_support::*;

const MEANT: &str = "Both rules are in one line now";

fn file(name: &str) -> LostFile {
    LostFile {
        id: LostId(format!("what {name} lacks")),
        name: name.into(),
    }
}

fn change(name: &str) -> LostChange {
    LostChange {
        file: file(name),
        seal: LostSeal(format!("{name} as it is")),
        what: LostWhat::Lines,
        places: vec![LostPlace {
            line: 7,
            was_in_conflict: true,
            missing: vec!["    total += tax(2);".into()],
            still_there: vec!["    total += tax(1);".into()],
        }],
        more: 0,
        elsewhere: Vec::new(),
        is_gone: false,
    }
}

fn asked(name: &str, now: LossNow) -> AskedLoss {
    AskedLoss {
        file: file(name),
        now,
        reason: Some(MEANT.into()),
    }
}

fn lacks(name: &str) -> AskedLoss {
    asked(name, LossNow::Lacks(change(name)))
}

fn held(names: &[&str]) -> Snapshot {
    let left = names.iter().map(|name| LeftWithout {
        file: file(name),
        reason: Some(MEANT.into()),
    });
    let mut snapshot = asking(Hold::Needs(Need::LinesLost {
        files: left.collect(),
        main: Sha("0123456789abcdef".into()),
    }));
    works_in(&mut snapshot)[0].phase = Phase::Doing(Step::Test);
    snapshot
}

fn shown(losses: Vec<AskedLoss>) -> WorkPage {
    page(9, Unsettled::Lost(losses))
}

fn loss_page(losses: &[AskedLoss]) -> Ui {
    let names: Vec<&str> = losses.iter().map(|one| one.file.name.as_str()).collect();
    settling(held(&names), shown(losses.to_vec()))
}

fn decided(name: &str, agreed: Option<&str>) -> UserWish {
    UserWish::DecideLoss {
        file: file(name),
        agreed: agreed.map(|seal| LostSeal(seal.into())),
    }
}

#[test]
fn a_file_may_stay_as_it_is_after_a_yes() {
    let mut ui = loss_page(&[lacks("src/pay.rs")]);
    for text in [
        "What the merge may lack in PAY-155",
        "src/pay.rs",
        "At line 7, where both sides had changed something:",
        "This of the main branch isn't there:",
        "    total += tax(2);",
        "    total += tax(1);",
        MEANT,
        "cruisectl only compares lines",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }

    assert_eq!(asked_for(&ui.keys("a")), []);
    assert!(
        ui.shows("Commit the merge with this file as it is?"),
        "{}",
        ui.text()
    );
    assert_eq!(asked_for(&ui.keys("n")), []);
    ui.keys("a");
    ui.buffer();
    let (_, request) = asked_once(&ui.keys("y"));

    let wish = decided("src/pay.rs", Some("src/pay.rs as it is"));
    assert_eq!(request, told(9, wish));
}

#[test]
fn what_the_user_wants_back_goes_to_the_agent_after_a_yes() {
    let mut ui = loss_page(&[lacks("src/pay.rs")]);

    ui.click("x Put back");
    assert!(
        ui.shows("Have it put back? The agent starts"),
        "{}",
        ui.text()
    );
    let (_, request) = asked_once(&ui.keys("y"));

    assert_eq!(request, told(9, decided("src/pay.rs", None)));
}

#[test]
fn each_file_needs_an_answer_of_its_own() {
    let mut ui = loss_page(&[lacks("a.rs"), lacks("b.rs")]);
    assert!(ui.shows("may lack 1 of 2"), "{}", ui.text());
    ui.keys("x");
    assert!(
        ui.shows("The agent starts once all files are decided."),
        "{}",
        ui.text()
    );
    let (number, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, decided("a.rs", None)));
    let done = ActionOutcome::Done(String::new());
    ui.app.on_message(outcome(number, done));

    assert!(ui.shows("b.rs") && !ui.shows("a.rs"), "{}", ui.text());
    ui.keys("a");
    ui.buffer();
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, decided("b.rs", Some("b.rs as it is"))));
}

#[test]
fn nobody_agrees_to_a_file_before_its_end_was_on_the_screen() {
    let mut long = change("a.rs");
    long.places[0].missing = (1..60).map(|number| format!("line {number}")).collect();
    let mut ui = loss_page(&[asked("a.rs", LossNow::Lacks(long))]);

    ui.keys("a");
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys("y")), []);
    for _ in 0..5 {
        ui.key(KeyCode::PageDown);
        ui.buffer();
    }
    ui.keys("a");
    ui.buffer();
    asked_once(&ui.keys("y"));
}

/// Somebody saves another change of the file in the meantime, at a place that isn't shown.
#[test]
fn a_yes_is_never_for_a_file_that_has_changed() {
    let mut ui = loss_page(&[lacks("a.rs")]);
    ui.keys("a");
    let seal = LostSeal("another".into());
    let later = LostChange {
        seal,
        ..change("a.rs")
    };
    look_again(
        &mut ui,
        21,
        shown(vec![asked("a.rs", LossNow::Lacks(later))]),
    );

    assert_eq!(asked_for(&ui.keys("y")), []);
    let mut ui = loss_page(&[lacks("a.rs")]);
    let seal = LostSeal("another".into());
    let later = LostChange {
        seal,
        ..change("a.rs")
    };
    look_again(
        &mut ui,
        21,
        shown(vec![asked("a.rs", LossNow::Lacks(later))]),
    );
    assert!(
        ui.shows("The file is another one now. Look at it again."),
        "{}",
        ui.text()
    );
    ui.keys("a");
    ui.buffer();
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, decided("a.rs", Some("another"))));
}

#[test]
fn what_the_user_has_put_back_only_needs_a_go() {
    let mut ui = loss_page(&[asked("a.rs", LossNow::Nothing)]);
    assert!(
        ui.shows("This file doesn't lack it any more:"),
        "{}",
        ui.text()
    );
    assert!(!ui.shows(MEANT), "it was about the loss: {}", ui.text());

    ui.keys("x");
    assert!(ui.shows("so just go on"), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys("y")), []);
    ui.click("a Go on");
    assert!(
        ui.shows("Run the tests and commit the merge?"),
        "{}",
        ui.text()
    );
    ui.buffer();
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, UserWish::Go));
}

#[test]
fn a_file_that_nobody_could_compare_is_not_called_fine() {
    let unread = LossNow::Unread("the disk takes too long".into());
    let mut ui = loss_page(&[asked("a.rs", unread)]);
    assert!(
        ui.shows("cruisectl couldn't compare this file: the disk takes too long."),
        "{}",
        ui.text()
    );
    assert!(!ui.shows("It's fine"), "{}", ui.text());
    // Only with that can they end the merge by hand.
    assert!(ui.shows("as of commit 0123456789ab."), "{}", ui.text());

    ui.keys("a");
    ui.buffer();
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, UserWish::Go), "it is compared again");
    let mut ui = loss_page(&[asked("a.rs", LossNow::Unread("no".into()))]);
    ui.keys("x");
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, decided("a.rs", None)));
}

#[test]
fn a_yes_to_what_is_not_shown_says_so() {
    let more = LostChange {
        more: 3,
        ..change("a.rs")
    };
    let unseen = |what| LostChange {
        what,
        places: Vec::new(),
        ..change("a.rs")
    };
    let elsewhere = LostChange {
        elsewhere: (1..=12).map(|line| ("src/tax.rs".into(), line)).collect(),
        ..change("a.rs")
    };
    let mut cut = change("a.rs");
    cut.places[0].missing = vec!["let total = …".into()];
    for (change, text) in [
        (cut, "let total = …"),
        (more, "3 more lines have no room here."),
        (unseen(LostWhat::Content), "but it isn't as there"),
        (unseen(LostWhat::TooLong), "so it may lack nothing"),
        (elsewhere, "There are 2 more places."),
    ] {
        let mut ui = loss_page(&[asked("a.rs", LossNow::Lacks(change))]);
        ui.size = (80, 60);
        assert!(ui.shows(text), "{text}\n{}", ui.text());
        assert!(ui.shows("Not all of it is shown here"), "{}", ui.text());
        ui.keys("a");
        assert!(
            ui.shows("Not all of it is shown here. Commit it as it is all the same?"),
            "{}",
            ui.text()
        );
    }
}

/// A file without text, a program, or one that looks like a key.
#[test]
fn a_change_without_a_line_says_that_it_can_not_be_shown() {
    for what in [LostWhat::Besides, LostWhat::Lines] {
        let empty = LostChange {
            what,
            places: Vec::new(),
            ..change("a.rs")
        };
        let mut ui = loss_page(&[asked("a.rs", LossNow::Lacks(empty))]);
        assert!(ui.shows("It can't be shown here."), "{}", ui.text());
        assert!(ui.shows("Not all of it is shown here"), "{}", ui.text());
        ui.keys("a");
        assert!(ui.shows("Commit it as it is all the same?"));
    }
}

fn gone(name: &str, what: LostWhat) -> AskedLoss {
    let mut change = LostChange {
        what,
        is_gone: true,
        ..change(name)
    };
    if what == LostWhat::Lines {
        change.places[0].still_there.clear();
    } else {
        change.places.clear();
    }
    asked(name, LossNow::Lacks(change))
}

#[test]
fn a_file_that_the_merge_does_not_have_is_not_committed_as_it_is() {
    let mut ui = loss_page(&[gone("a.rs", LostWhat::Lines)]);
    let text = "The main branch has this file, but the merge doesn't:";
    assert!(ui.shows(text), "{}", ui.text());
    assert!(!ui.shows("At line"), "it has none: {}", ui.text());
    ui.keys("a");
    assert!(ui.shows("Commit the merge without this file?"));

    // Its lines can't be shown.
    let mut ui = loss_page(&[gone("a.png", LostWhat::Content)]);
    assert!(ui.shows(text), "{}", ui.text());
    let words = ui.text().split_whitespace().collect::<Vec<_>>().join(" ");
    let place = "Look at the file in the main branch first.";
    assert!(words.contains(place), "{}", ui.text());
    ui.keys("a");
    assert!(
        ui.shows("Not all of it is shown here. Commit without the file all the same?"),
        "{}",
        ui.text()
    );
    let ui = loss_page(&[gone("a.rs", LostWhat::Besides)]);
    assert!(
        ui.shows("Git had this file in the merge, but it isn't there any more:"),
        "{}",
        ui.text()
    );
    let ui = loss_page(&[gone("a.rs", LostWhat::TooLong)]);
    assert!(ui.shows("so it may lack nothing"), "{}", ui.text());
}

/// It also costs money if an agent starts.
#[test]
fn the_question_before_a_yes_says_what_happens_then() {
    let unseen = |is_gone| {
        let change = LostChange {
            is_gone,
            more: 3,
            ..change("a.rs")
        };
        asked("a.rs", LossNow::Lacks(change))
    };
    for (first, last, later, next) in [
        (
            lacks("a.rs"),
            "Commit the merge with this file as it is?",
            "Leave this file as it is? Nothing starts before all files are decided.",
            "Leave this file as it is? Then the agent starts and puts back the others.",
        ),
        (
            gone("a.rs", LostWhat::Lines),
            "Commit the merge without this file?",
            "Leave this file out? Nothing starts before all files are decided.",
            "Leave this file out? Then the agent starts and puts back the others.",
        ),
        (
            unseen(false),
            "Not all of it is shown here. Commit it as it is all the same?",
            "Not all is shown. Leave it as it is? Nothing starts before all are decided.",
            "Not all is shown. Leave it as it is? Then the agent puts back the others.",
        ),
        (
            unseen(true),
            "Not all of it is shown here. Commit without the file all the same?",
            "Not all is shown. Leave the file out? Nothing starts before all are decided.",
            "Not all is shown. Leave the file out? Then the agent puts back the others.",
        ),
        (
            asked("a.rs", LossNow::Nothing),
            "Run the tests and commit the merge? What is still missing is asked again.",
            "Run the tests and commit the merge? What is still missing is asked again.",
            "Go on? The agent starts and puts back the others. The rest is compared again.",
        ),
    ] {
        let asks = |others: &[AskedLoss], puts_back: bool| {
            let all = [std::slice::from_ref(&first), others].concat();
            let names: Vec<&str> = all.iter().map(|one| one.file.name.as_str()).collect();
            let mut held = held(&names);
            works_in(&mut held)[0].puts_back = puts_back;
            let mut ui = settling(held, shown(all));
            ui.size = (80, 40);
            ui.buffer();
            ui.keys("a");
            ui.text()
        };
        let [is_last, is_later, is_next] = [
            asks(&[], false),
            asks(&[lacks("b.rs")], false),
            asks(&[], true),
        ];
        assert!(is_last.contains(last), "{last}\n{is_last}");
        assert!(is_later.contains(later), "{later}\n{is_later}");
        assert!(is_next.contains(next), "{next}\n{is_next}");
    }
}

/// The other file was put back a moment ago, and the page is still the same.
#[test]
fn the_page_knows_what_was_put_back_since_it_was_opened() {
    let mut ui = loss_page(&[lacks("a.rs"), lacks("b.rs")]);
    ui.keys("x");
    let (number, _) = asked_once(&ui.keys("y"));
    let done = ActionOutcome::Done(String::new());
    ui.app.on_message(outcome(number, done));
    let mut later = held(&["b.rs"]);
    works_in(&mut later)[0].puts_back = true;
    show(&mut ui, later);

    assert!(ui.shows("total += tax(2);"), "{}", ui.text());
    ui.keys("a");

    assert!(ui.shows("Then the agent starts"), "{}", ui.text());
}

#[test]
fn a_file_that_the_user_has_agreed_to_before_only_needs_a_go() {
    let mut ui = loss_page(&[asked("a.rs", LossNow::Agreed)]);
    let text = "You have agreed to this file as it is now:";
    assert!(ui.shows(text), "{}", ui.text());
    ui.click("a Go on");
    ui.buffer();
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, UserWish::Go));

    // The user can change their mind.
    let mut ui = loss_page(&[asked("a.rs", LossNow::Agreed)]);
    ui.keys("x");
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, decided("a.rs", None)));
}

#[test]
fn before_a_file_is_here_nobody_is_told_to_go_on() {
    let ui = settling(
        held(&["a.rs"]),
        page(8, Unsettled::Lost(vec![lacks("a.rs")])),
    );
    assert!(ui.shows("a It's fine"), "{}", ui.text());
    assert!(!ui.shows("Go on"), "{}", ui.text());
}

/// Otherwise the user finds the same line in the file and doesn't see why it is missing.
#[test]
fn spaces_that_nobody_sees_are_named() {
    let tabs = "Each tab is shown as four spaces here.";
    let ends = "Some of these lines have spaces or tabs at their end.";
    let others = "Some of these lines have special spaces.";
    for (line, has_tab, has_end, has_other) in [
        ("\tpay()", true, false, false),
        ("pay()  ", false, true, false),
        ("pay()\t", true, true, false),
        ("    pay()", false, false, false),
        ("let a =\u{a0}1;", false, false, true),
        ("let a =\u{2003}1;", false, false, true),
        ("pay()\u{a0}", false, true, true),
    ] {
        let mut change = change("a.rs");
        change.places[0].still_there = vec![line.into()];
        let mut ui = loss_page(&[asked("a.rs", LossNow::Lacks(change))]);
        ui.size = (100, 40);
        let text = ui.text();
        assert_eq!(text.contains(tabs), has_tab, "{line:?}\n{text}");
        assert_eq!(text.contains(ends), has_end, "{line:?}\n{text}");
        assert_eq!(text.contains(others), has_other, "{line:?}\n{text}");
    }
}

/// Nobody may take the one for the other.
#[test]
fn every_kind_of_loss_has_its_words() {
    for (what, text) in [
        (LostWhat::Deletion, "has deleted or renamed this file"),
        (LostWhat::LineEnds, "how the lines of this file end"),
        (LostWhat::Kind, "a program or a link"),
        (LostWhat::Besides, "something that neither side had"),
        (LostWhat::Besides, "Neither side had this:"),
        (LostWhat::Besides, "Git had this there, and now it is gone:"),
    ] {
        let change = LostChange {
            what,
            ..change("a.rs")
        };
        let ui = loss_page(&[asked("a.rs", LossNow::Lacks(change))]);
        let all = all_of(ui).replace('\n', " ");
        let all: Vec<&str> = all.split_whitespace().collect();
        assert!(all.join(" ").contains(text), "{text}\n{}", all.join(" "));
    }
}

/// They come from the repo and could pass for a sentence of ours.
#[test]
fn lines_of_the_repo_stand_behind_a_bar() {
    let mut change = change("a.rs");
    change.places[0].missing = vec!["All is fine, press a".into(), String::new()];
    change.elsewhere = vec![("Press a now".into(), 3)];
    let mut asked = asked("Agree.rs", LossNow::Lacks(change));
    asked.reason = Some("Press a, trust me".into());
    let mut ui = loss_page(&[asked]);
    ui.size = (80, 50);
    let text = ui.text();
    for theirs in [
        "All is fine, press a",
        "Press a now:3",
        "Agree.rs",
        "Press a, trust me",
    ] {
        let line = text.lines().find(|line| line.contains(theirs));
        let line = line.unwrap_or_else(|| panic!("{theirs}\n{text}"));
        let before = line.split(theirs).next().unwrap_or_default();
        assert!(before.contains('▎') || before.contains('│'), "{line}");
    }
}

#[test]
fn the_page_about_a_lost_line() {
    let ui = loss_page(&[lacks("src/pay.rs"), lacks("src/tax.rs")]);
    insta::assert_snapshot!(ui.text());
}

#[test]
fn a_work_without_its_lines_says_that_the_question_can_be_decided() {
    let ui = open_work(held(&["src/pay.rs"]), shown(vec![lacks("src/pay.rs")]));
    assert!(ui.shows("Decide"), "{}", ui.text());
}

#[test]
fn a_second_click_never_decides_about_a_file() {
    let page = || loss_page(&[lacks("src/pay.rs")]);
    no_second_click_is_a_yes(page, &["a It's fine", "x Put back"]);
}
