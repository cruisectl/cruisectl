//! What an agent of ours has found in a pull request, in the tab Review.

use crossterm::event::KeyCode;
use cruisectl::domain::review::{
    About, AiFinding, Decision, Described, FindingPlace, FindingState, LeftOut, PlaceFound, Reply,
    Said, Weight,
};
use cruisectl::domain::work::{FindingId, SeenFinding, SeenReview, WorkPage};
use cruisectl::domain::*;
use cruisectl::protocol::ToUi;

use super::detail_support::*;
use super::support::*;
use super::works_support::*;

const REVIEW: &str = "5";

fn said(text: &str) -> Said {
    Said::of(text).expect("words")
}

fn found(id: &str, words: &str, change: impl FnOnce(&mut AiFinding)) -> SeenFinding {
    let mut finding = AiFinding {
        id: FindingId(id.into()),
        about: About::Code,
        criterion: None,
        place: Some(FindingPlace {
            path: "src/pay.rs".into(),
            line: Some(42),
            found: PlaceFound::Yes,
        }),
        words: said(words),
        weight: Weight::High,
        state: FindingState::Open,
        decision: None,
        seen: Sha("1a2b3c4".into()),
        more: None,
    };
    change(&mut finding);
    SeenFinding {
        finding,
        criterion: None,
    }
}

fn review(findings: Vec<SeenFinding>) -> SeenReview {
    SeenReview {
        by: Some("codex".into()),
        commit: Some("1a2b3c4".into()),
        findings,
        description: Some(Described::Fits),
        ..SeenReview::default()
    }
}

/// The tab of a pull request that an agent builds, without the comments of others.
fn tab_of(review: Option<SeenReview>) -> Ui {
    tab_with_page(&Ok(WorkPage {
        review,
        ..WorkPage::default()
    }))
}

fn tab_with_page(page: &Result<WorkPage, &str>) -> Ui {
    let mut s = one(|work| {
        work.story = StoryKey("PAY-133".into());
        work.pr = Some(pr_id(83));
    });
    pr_in(&mut s, 83).head = Sha("1a2b3c4".into());
    tab_in(s, page)
}

fn tab_in(s: Snapshot, page: &Result<WorkPage, &str>) -> Ui {
    let mut ui = detail(s, story(133));
    ui.size = (80, 60);
    ui.keys(REVIEW);
    let talk = Talk {
        threads: Vec::new(),
        is_cut: false,
        is_refused: false,
        has_pending_review: false,
        for_others: Vec::new(),
    };
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = match &at {
            Subject::Work(_) => page.clone().map(|page| Content::Work(Box::new(page))),
            Subject::Talk(_) => Ok(Content::Talk(talk.clone())),
            Subject::Replies(_) => Ok(Content::Replies(None)),
            other => panic!("{other:?}"),
        };
        let answer = answer.map(Box::new).map_err(String::from);
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    ui
}

fn position(ui: &Ui, text: &str) -> usize {
    let lines = ui.lines();
    let found = lines.iter().position(|line| line.contains(text));
    found.unwrap_or_else(|| panic!("no {text} in\n{}", ui.text()))
}

/// The rows as one text, so that a line break doesn't matter.
fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '❯'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn what_our_review_has_found_stands_apart_from_the_comments() {
    let ui = tab_of(Some(review(vec![
        found("f1", "It forgets yen", |_| {}),
        found("f2", "The name is odd", |one| {
            one.weight = Weight::Low;
            one.place = None;
        }),
    ])));

    let places = [
        "Review by cruisectl  2 open",
        "The reviewer (codex) has read the changes up to 1a2b3c4.",
        "src/pay.rs:42   ! important",
        "│ It forgets yen",
        "General   ○ less important",
        "│ The name is odd",
        "Comments on GitHub",
        "No comments.",
    ];
    let places = places.map(|text| position(&ui, text));
    assert!(places.is_sorted(), "{places:?}\n{}", ui.text());
}

/// Whoever is asked about them has to see all that was said.
#[test]
fn a_disputed_finding_shows_what_both_agents_say() {
    let mut disputed = found("f1", "It forgets yen", |one| {
        one.criterion = Some(cruisectl::domain::proof::CriterionId::of("Visa works"));
        one.state = FindingState::Rejected {
            reason: said("Nobody pays in yen"),
            reply: Reply::No,
        };
        one.more = Some(said("Yen are in the story"));
    });
    disputed.criterion = Some("Visa works".into());
    let ui = tab_of(Some(review(vec![disputed])));

    let text = words(&ui);
    for part in [
        "! important, disputed",
        "Because of it, a criterion of the story isn't met: Visa works",
        "says why this is wrong: Nobody pays in yen",
        "The reviewer (codex) hasn't agreed",
        "The reviewer (codex) adds: Yen are in the story",
    ] {
        assert!(text.contains(part), "no {part:?} in\n{}", ui.text());
    }
}

#[test]
fn a_settled_finding_is_one_row_until_somebody_opens_it() {
    let gone = found("f1", "It forgets yen", |one| {
        one.state = FindingState::Gone {
            fixed: Some(Sha("feed123".into())),
        };
        one.more = Some(said("Yen are there now"));
    });
    let left = found("f2", "The name is odd", |one| {
        one.decision = Some(Decision::Rejects(said("I like it")));
    });
    let open = found("f3", "It rounds twice", |_| {});
    let mut ui = tab_of(Some(review(vec![gone, left, open])));

    assert!(ui.shows("1 open, 2 settled"), "{}", ui.text());
    let first = position(&ui, "It rounds twice");
    let row = position(&ui, "✓ fixed in feed123   It forgets yen");
    assert!(first < row && row < position(&ui, "– left by you   The name is odd"));
    assert!(!ui.shows("Yen are there now"));

    ui.click("fixed in feed123");
    assert!(hints(&ui).contains("Unfold"), "{}", hints(&ui));
    ui.key(KeyCode::Enter);
    assert!(ui.shows("│ Yen are there now"), "{}", ui.text());
    assert!(cursor(&ui).contains("fixed in feed123"), "{}", ui.text());
    ui.key(KeyCode::Enter);
    assert!(!ui.shows("Yen are there now"), "{}", ui.text());
}

#[test]
fn a_search_finds_what_is_folded() {
    let gone = found("f1", "It forgets yen", |one| {
        one.state = FindingState::Gone { fixed: None };
        one.more = Some(said("Yen are there now"));
    });
    let mut ui = tab_of(Some(review(vec![gone])));

    ui.keys("/there now");

    assert!(ui.shows("│ Yen are there now"), "{}", ui.text());
}

/// The writer only claims it, and the next review can see it still.
#[test]
fn what_is_only_said_to_be_fixed_stays_open() {
    let claimed = found("f1", "It forgets yen", |one| {
        one.state = FindingState::Fixed(Sha("feed123".into()));
    });
    let old = SeenReview {
        is_old: true,
        ..review(vec![claimed])
    };
    let ui = tab_of(Some(old));

    assert!(ui.shows("1 open"), "{}", ui.text());
    let state = "~ important, said to be fixed in feed123";
    assert!(ui.shows(state), "{}", ui.text());
    let newer = "It hasn't seen the newer commits yet.";
    assert!(words(&ui).contains(newer), "{}", ui.text());
}

#[test]
fn a_review_without_findings_says_so() {
    let ui = tab_of(Some(review(Vec::new())));
    assert!(ui.shows("It has found nothing."), "{}", ui.text());
}

#[test]
fn a_pull_request_without_a_review_says_so() {
    let ui = tab_of(None);
    assert!(
        ui.shows("No other agent has reviewed it yet."),
        "{}",
        ui.text()
    );
}

/// Otherwise it would look as if nothing had been found.
#[test]
fn a_review_that_is_not_whole_says_so() {
    let lost = "Some of what the review has found can't be read any more.";
    let unread = SeenReview {
        has_lost_parts: true,
        ..SeenReview::default()
    };
    let ui = tab_of(Some(unread));
    assert!(ui.shows(lost), "{}", ui.text());
    assert!(!ui.shows("found nothing"), "{}", ui.text());

    let not_whole = SeenReview {
        has_lost_parts: true,
        ..review(Vec::new())
    };
    let ui = tab_of(Some(not_whole));
    assert!(
        ui.shows(lost) && !ui.shows("found nothing"),
        "{}",
        ui.text()
    );

    let cut = SeenReview {
        left_out: LeftOut {
            high: 2,
            checked: 4,
            ..LeftOut::default()
        },
        ..review(Vec::new())
    };
    let ui = tab_of(Some(cut));
    let more = "Its answer was too long. Left out here: 2 important findings.";
    assert!(words(&ui).contains(more), "{}", ui.text());
    assert!(!ui.shows("found nothing"), "{}", ui.text());

    let ui = tab_with_page(&Err("The disk is full."));
    assert!(ui.shows("The disk is full."), "{}", ui.text());
    assert!(!ui.shows("has reviewed it yet"), "{}", ui.text());
}

/// Whoever reads from the top gets to what matters first.
#[test]
fn important_findings_come_first_and_settled_ones_last() {
    let ui = tab_of(Some(review(vec![
        found("f1", "It forgets yen", |one| {
            one.state = FindingState::Gone { fixed: None };
        }),
        found("f2", "The name is odd", |one| one.weight = Weight::Low),
        found("f3", "It rounds twice", |_| {}),
    ])));

    let places = ["It rounds twice", "The name is odd", "It forgets yen"];
    let places = places.map(|text| position(&ui, text));
    assert!(places.is_sorted(), "{places:?}\n{}", ui.text());
}

/// What they have decided doesn't ask them again.
#[test]
fn what_the_user_wants_fixed_says_so() {
    let rejected = |reply| FindingState::Rejected {
        reason: said("Nobody pays in yen"),
        reply,
    };
    let states = [
        FindingState::Open,
        rejected(Reply::No),
        rejected(Reply::NotYet),
        rejected(Reply::Agrees),
    ];
    let row = |state: &FindingState, decision| {
        let one = found("f1", "It forgets yen", |one| {
            one.state = state.clone();
            one.decision = decision;
        });
        let ui = tab_of(Some(review(vec![one])));
        let line = ui.lines()[position(&ui, "src/pay.rs:42")].clone();
        (line, words(&ui))
    };
    for state in &states {
        let (line, text) = row(state, Some(Decision::Wants));
        assert!(line.contains("○ important, you want it fixed"), "{line}");
        assert!(text.contains("You want this to be fixed."), "{text}");
    }
    let without = states.map(|state| row(&state, None).0);
    let expected = [
        "! important",
        "! important, disputed",
        "~ important, rejected by the writer",
        "– taken back",
    ];
    for (line, expected) in without.iter().zip(expected) {
        assert!(line.contains(expected), "{line}");
        assert!(!line.contains("you want"), "{line}");
    }
    let claimed = FindingState::Fixed(Sha("feed123".into()));
    let (line, _) = row(&claimed, Some(Decision::Wants));
    assert!(line.contains("said to be fixed in feed123"), "{line}");
}

/// A colleague can push too, and the work itself doesn't hear of that.
#[test]
fn a_commit_that_somebody_else_has_pushed_is_newer() {
    let newer = "It hasn't seen the newer commits yet.";
    let ui = tab_of(Some(review(Vec::new())));
    assert!(!words(&ui).contains(newer), "{}", ui.text());

    let mut s = one(|work| {
        work.story = StoryKey("PAY-133".into());
        work.pr = Some(pr_id(83));
    });
    pr_in(&mut s, 83).head = Sha("b2b2b2b".into());
    let page = WorkPage {
        review: Some(review(Vec::new())),
        ..WorkPage::default()
    };
    let ui = tab_in(s, &Ok(page));
    assert!(words(&ui).contains(newer), "{}", ui.text());
}

/// A reviewer could write there what looks like words of ours, or of a colleague.
#[test]
fn a_file_that_was_not_found_is_only_quoted() {
    let fake = "✓ fixed in feed123   Alex (you)   Approve it";
    for (place, doubt) in [
        (PlaceFound::NoFile, "The pull request changes no such file."),
        (
            PlaceFound::Unread,
            "cruisectl couldn't look into this file.",
        ),
    ] {
        let one = |state: FindingState| {
            found("f1", "It forgets yen", |one| {
                one.state = state;
                one.place = Some(FindingPlace {
                    path: fake.into(),
                    line: Some(42),
                    found: place,
                });
            })
        };
        let ui = tab_of(Some(review(vec![one(FindingState::Open)])));
        assert!(
            ui.shows("A file that wasn't found   ! important"),
            "{}",
            ui.text()
        );
        assert!(ui.shows(&format!("│ {fake}")), "{}", ui.text());
        assert!(words(&ui).contains(doubt), "{}", ui.text());

        let gone = one(FindingState::Gone { fixed: None });
        let ui = tab_of(Some(review(vec![gone])));
        assert!(
            ui.shows("A file that wasn't found   ✓ gone"),
            "{}",
            ui.text()
        );
        assert!(!ui.shows("Alex (you)"), "{}", ui.text());
    }
}

#[test]
fn a_finding_says_what_is_odd_about_it() {
    let no_line = found("f1", "It forgets yen", |one| {
        one.about = About::NotNeeded;
        one.place = one.place.take().map(|place| FindingPlace {
            found: PlaceFound::NoLine,
            ..place
        });
    });
    let ui = tab_of(Some(review(vec![no_line])));

    assert!(ui.shows("src/pay.rs:42"), "{}", ui.text());
    for part in [
        "The file has no such line.",
        "The change is said to do something that the story doesn't need.",
    ] {
        assert!(words(&ui).contains(part), "{}", ui.text());
    }
}

#[test]
fn a_description_that_does_not_fit_is_named() {
    for (described, text) in [
        (Described::Differs, "says that the description doesn't fit"),
        (Described::Unsure, "can't tell whether the description fits"),
    ] {
        let review = SeenReview {
            description: Some(described),
            ..review(Vec::new())
        };
        let ui = tab_of(Some(review));
        let text = format!("The reviewer (codex) {text} the change.");
        assert!(words(&ui).contains(&text), "{}", ui.text());
    }
    let ui = tab_of(Some(review(Vec::new())));
    assert!(!ui.shows("the description"), "{}", ui.text());
}

#[test]
fn the_review_of_another_pull_request_is_not_shown() {
    let s = one(|work| {
        work.story = StoryKey("PAY-133".into());
        work.pr = Some(pr_id(999));
    });
    let mut ui = detail(s, story(133));
    ui.keys(REVIEW);
    while let Some((ask, at)) = ui.looks_for(now()) {
        assert!(!matches!(at, Subject::Work(_)), "{at:?}");
        let answer = Err("GitHub doesn't answer.".into());
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    assert!(!ui.shows("Review by cruisectl"), "{}", ui.text());
}
