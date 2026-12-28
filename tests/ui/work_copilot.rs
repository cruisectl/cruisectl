//! What the user sees of the reviews by Copilot, and what they can do about them.

use cruisectl::domain::work::{
    CopilotPart, CopilotView, Hold, Need, Phase, Step, UserWish, WorkRequest,
};
use cruisectl::domain::{Gap, Snapshot};

use super::detail_support::*;
use super::support::*;
use super::works_support::*;

fn with(part: CopilotPart) -> CopilotView {
    let is_on = matches!(part, CopilotPart::Asks | CopilotPart::AsksAgain(_));
    let is_off = matches!(part, CopilotPart::Off(_) | CopilotPart::OffByUser);
    CopilotView {
        part,
        is_question: false,
        can_ask: !is_on,
        can_skip: !is_off,
    }
}

fn showing(copilot: Option<CopilotView>) -> Snapshot {
    one(|x| {
        x.phase = Phase::Checking;
        x.since = ago(9);
        x.copilot = copilot;
    })
}

/// Nobody can tell whether a request was sent.
fn asking() -> Snapshot {
    let copilot = CopilotView {
        is_question: true,
        can_ask: true,
        ..with(CopilotPart::Asks)
    };
    let mut s = showing(Some(copilot));
    let work = &mut works_in(&mut s)[0];
    work.phase = Phase::Doing(Step::AskCopilot);
    work.hold = Some(Hold::Needs(Need::StepUnclear(Step::AskCopilot)));
    s
}

fn opened(s: Snapshot) -> Ui {
    let mut ui = open_work(s, red_page());
    ui.size.0 = 120;
    ui
}

fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '|'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn a_work_says_whether_copilot_reviews_it() {
    let gone = "You have no reviews by Copilot left.";
    let cases = [
        (
            CopilotPart::Asks,
            "Copilot asked to review each pushed commit, which can cost money",
        ),
        (
            CopilotPart::AsksAgain("It is busy.".into()),
            "Copilot asked again later. It is busy.",
        ),
        (
            CopilotPart::LeftOut("It never came.".into()),
            "Copilot no review of this commit. It never came.",
        ),
        (
            CopilotPart::Off(gone.into()),
            "Copilot not asked any more. You have no reviews by Copilot left.",
        ),
        (
            CopilotPart::OffByUser,
            "Copilot not asked any more, as you wanted",
        ),
    ];
    for (part, text) in cases {
        let ui = opened(showing(Some(with(part))));
        assert!(words(&ui).contains(text), "{text}\n{}", ui.text());
    }
    let ui = opened(showing(None));
    assert!(!ui.shows("Copilot"), "{}", ui.text());
}

#[test]
fn a_question_about_copilot_names_all_ways_out() {
    let ui = opened(asking());
    let words = words(&ui);
    for text in [
        "It's unclear whether Copilot was asked for a review.",
        "Look at the pull request.",
        "go on to look again, have it asked once more, or go on without it",
    ] {
        assert!(words.contains(text), "{text}\n{}", ui.text());
    }
    let mut narrow = opened(asking());
    narrow.size.0 = 80;
    assert!(
        hints(&narrow).contains("r Ask Copilot"),
        "{}",
        hints(&narrow)
    );
    let line = hints(&ui);
    for hint in ["a Go on", "r Ask Copilot", "A Skip Copilot", "x Drop"] {
        assert!(line.contains(hint), "{hint}\n{line}");
    }
}

#[test]
fn copilot_is_asked_again_only_after_a_yes_that_knows_the_price() {
    for by_mouse in [false, true] {
        let mut ui = opened(asking());
        let sent = if by_mouse {
            ui.click("r Ask Copilot")
        } else {
            ui.keys("r")
        };
        assert_eq!(asked_for(&sent), []);
        assert!(ui.shows("Please confirm"), "{}", ui.text());
        assert!(words(&ui).contains("that can cost money"), "{}", ui.text());
        let (_, request) = asked_once(&ui.keys("y"));
        let wanted = WorkRequest::Tell {
            work: id(1),
            seen: ago(9),
            what: UserWish::AskCopilot,
        };
        assert_eq!(request, wanted);
    }
    let mut ui = opened(asking());
    ui.keys("r");
    assert_eq!(asked_for(&ui.keys("n")), []);
}

#[test]
fn a_work_goes_on_without_copilot_after_a_yes() {
    for by_mouse in [false, true] {
        let mut ui = opened(showing(Some(with(CopilotPart::Asks))));
        let sent = if by_mouse {
            ui.click("A Skip Copilot")
        } else {
            ui.keys("A")
        };
        assert_eq!(asked_for(&sent), []);
        let text = "only our own review counts";
        assert!(words(&ui).contains(text), "{}", ui.text());
        let (_, request) = asked_once(&ui.keys("y"));
        let wanted = WorkRequest::Tell {
            work: id(1),
            seen: ago(9),
            what: UserWish::WithoutCopilot,
        };
        assert_eq!(request, wanted);
    }
}

/// Another question isn't answered by this, so it isn't there to be read.
#[test]
fn only_a_question_about_copilot_is_repeated() {
    let mut ui = opened(asking());
    ui.keys("A");
    assert!(
        question(&ui).contains("It's unclear whether"),
        "{}",
        ui.text()
    );

    let mut s = showing(Some(with(CopilotPart::LeftOut("It never came.".into()))));
    works_in(&mut s)[0].hold = Some(asks_about_tests());
    for key in ["r", "A"] {
        let mut ui = opened(s.clone());
        ui.keys(key);
        assert!(ui.shows("Please confirm"), "{}", ui.text());
        assert!(!question(&ui).contains("tests"), "{}", ui.text());
    }
}

#[test]
fn where_copilot_has_nothing_to_do_the_keys_say_why() {
    let on = || Some(with(CopilotPart::Asks));
    let off = || Some(with(CopilotPart::OffByUser));
    let changed = |copilot, phase, hold| {
        let mut s = showing(copilot);
        let work = &mut works_in(&mut s)[0];
        (work.phase, work.hold) = (phase, hold);
        if let Some(copilot) = &mut work.copilot {
            (copilot.can_ask, copilot.can_skip) = (false, false);
        }
        s
    };
    let checking = Phase::Checking;
    let cases = [
        ("r", showing(None), "Your settings don't ask Copilot"),
        ("A", showing(None), "Your settings don't ask Copilot"),
        ("r", showing(on()), "Copilot is asked by itself"),
        ("A", showing(off()), "r has it asked again."),
        (
            "r",
            changed(off(), Phase::Merged, None),
            "This work is over",
        ),
        ("A", changed(on(), Phase::Merged, None), "This work is over"),
        ("A", changed(on(), Phase::WithTeam, None), "The team has it"),
        (
            "A",
            changed(on(), checking, Some(Hold::TakenOver)),
            "You have taken over",
        ),
    ];
    for (key, s, why) in cases {
        let mut ui = opened(s);
        assert_eq!(asked_for(&ui.keys(key)), [], "{why}");
        assert!(!ui.shows("Please confirm"), "{why}\n{}", ui.text());
        assert!(ui.bottom().contains(why), "{why}\n{}", ui.text());
    }
}

#[test]
fn the_list_of_works_takes_the_keys_for_copilot_too() {
    let mut s = queue();
    for work in works_in(&mut s) {
        work.copilot = Some(with(CopilotPart::Asks));
    }
    let mut ui = Ui::showing(s);
    ui.command(":queue");
    ui.size = (160, 45);
    assert!(hints(&ui).contains("A Skip Copilot"), "{}", hints(&ui));
    ui.keys("A");
    let (_, request) = asked_once(&ui.keys("y"));
    let is_it = matches!(
        request,
        WorkRequest::Tell {
            what: UserWish::WithoutCopilot,
            ..
        }
    );
    assert!(is_it, "{request:?}");
}

#[test]
fn how_a_question_about_copilot_looks() {
    let mut ui = opened(asking());
    ui.size = (100, 30);
    insta::assert_snapshot!("copilot_unclear_100x30", ui.text());
    ui.keys("r");
    insta::assert_snapshot!("copilot_again_100x30", ui.text());
}

/// It can be a whole review, so only the user can tell.
#[test]
fn a_question_about_an_unclear_review_says_what_to_do() {
    let mut s = asking();
    let work = &mut works_in(&mut s)[0];
    work.phase = Phase::Checking;
    work.hold = Some(Hold::Needs(Need::Unproven(vec![Gap::AiReviewUnclear {
        who: "Copilot".into(),
        says: "## Approval recommended".into(),
    }])));
    let mut ui = opened(s);
    let line = hints(&ui);
    assert!(line.contains("Ask Copilot"), "{line}");
    assert!(line.contains("Skip Copilot"), "{line}");
    ui.size = (80, 24);
    for part in ["Approval recommended", "Read it on GitHub."] {
        assert!(words(&ui).contains(part), "{}", ui.text());
    }
    ui.size = (100, 30);
    ui.keys("r");
    insta::assert_snapshot!("copilot_unclear_review_100x30", ui.text());
}

#[test]
fn only_what_the_user_can_do_about_copilot_is_offered() {
    let off = CopilotPart::Off("No reviews left.".into());
    for (part, asks, skips) in [
        (Some(CopilotPart::Asks), false, true),
        (Some(off), true, false),
        (None, false, false),
    ] {
        let line = hints(&opened(showing(part.map(with))));
        assert_eq!(line.contains("Ask Copilot"), asks, "{line}");
        assert_eq!(line.contains("Skip Copilot"), skips, "{line}");
    }
}

/// Both have the same key, and only one of them costs money for a review.
#[test]
fn while_a_story_is_in_question_the_key_checks_it_and_asks_no_copilot() {
    let mut s = showing(Some(with(CopilotPart::OffByUser)));
    let work = &mut works_in(&mut s)[0];
    work.phase = Phase::Doing(Step::Readiness);
    work.hold = Some(Hold::Needs(Need::NotChecked("No answer".into())));
    let mut ui = opened(s);
    ui.size.0 = 200;
    let line = hints(&ui);
    assert_eq!(line.matches("r Check again").count(), 1, "{line}");
    assert!(!line.contains("Ask Copilot"), "{line}");
    ui.keys("r");
    assert!(!ui.shows("Ask Copilot"), "{}", ui.text());
    let (_, request) = asked_once(&ui.keys("y"));
    let WorkRequest::Tell { what, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(what, UserWish::CheckAgain);
}
