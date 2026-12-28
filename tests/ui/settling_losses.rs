//! Files in which a merge may lack something of the main branch.

use crossterm::event::KeyCode;
use cruisectl::domain::work::{
    AskedLoss, Hold, LeftWithout, LossNow, LostChange, LostFile, LostId, LostPlace, LostSeal,
    LostWhat, Need, Phase, Step, Unsettled, UserWish, WorkPage,
};
use cruisectl::domain::{Sha, Snapshot};
use cruisectl::protocol::ActionOutcome;

use super::settling::{all_of, asking, look_again, page, settling, told};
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

fn loss_page(losses: Vec<AskedLoss>) -> Ui {
    let names: Vec<&str> = losses.iter().map(|one| one.file.name.as_str()).collect();
    settling(held(&names), shown(losses.clone()))
}

fn decided(name: &str, agreed: Option<&str>) -> UserWish {
    UserWish::DecideLoss {
        file: file(name),
        agreed: agreed.map(|seal| LostSeal(seal.into())),
    }
}

#[test]
fn a_file_may_stay_as_it_is_after_a_yes() {
    let mut ui = loss_page(vec![lacks("src/pay.rs")]);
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
    let mut ui = loss_page(vec![lacks("src/pay.rs")]);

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
    let mut ui = loss_page(vec![lacks("a.rs"), lacks("b.rs")]);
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
    let mut ui = loss_page(vec![asked("a.rs", LossNow::Lacks(long))]);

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
    let mut ui = loss_page(vec![lacks("a.rs")]);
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
    let mut ui = loss_page(vec![lacks("a.rs")]);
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
    let mut ui = loss_page(vec![asked("a.rs", LossNow::Nothing)]);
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
    let mut ui = loss_page(vec![asked("a.rs", unread)]);
    assert!(
        ui.shows("cruisectl couldn't compare this file: the disk takes too long."),
        "{}",
        ui.text()
    );
    assert!(!ui.shows("It's fine"), "{}", ui.text());

    ui.keys("a");
    ui.buffer();
    let (_, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, UserWish::Go), "it is compared again");
    let mut ui = loss_page(vec![asked("a.rs", LossNow::Unread("no".into()))]);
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
        let mut ui = loss_page(vec![asked("a.rs", LossNow::Lacks(change))]);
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
        let ui = loss_page(vec![asked("a.rs", LossNow::Lacks(change))]);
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
    let mut ui = loss_page(vec![asked]);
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
    let ui = loss_page(vec![lacks("src/pay.rs"), lacks("src/tax.rs")]);
    insta::assert_snapshot!(ui.text());
}

#[test]
fn a_work_without_its_lines_says_that_the_question_can_be_decided() {
    let ui = open_work(held(&["src/pay.rs"]), shown(vec![lacks("src/pay.rs")]));
    assert!(ui.shows("Decide"), "{}", ui.text());
}
