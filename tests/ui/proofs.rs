//! What shows that each criterion of a story is met, in the tab Overview, and the file or the
//! log that opens from there.

use cruisectl::domain::proof::{
    CheckBy, CiJob, CriterionId, Fit, Opens, ProofFile, ProofPage, ProofState, RunBy, Seen,
    SeenCheck, SeenDispute, SeenProof, SeenWay, Target, Why,
};
use cruisectl::domain::work::Phase;
use cruisectl::domain::{Content, Log, Sha, Snapshot, Subject};
use cruisectl::protocol::ToUi;
use ratatui::style::Color;

use super::detail_support::*;
use super::failing::numbered;
use super::lists::{assert_order, assert_shows};
use super::signs::{in_colors, look_of, on_white};
use super::support::*;
use super::works_support::*;

const JOB_PAGE: &str = "https://github.com/shop/billing-api/actions/runs/7/job/9";

/// A criterion that the test `refunds_a_part` shows.
pub fn proof(text: &str, change: impl FnOnce(&mut SeenProof)) -> SeenProof {
    let mut proof = SeenProof {
        criterion: CriterionId::of(text),
        text: text.into(),
        target: Some(test()),
        state: seen_by(RunBy::Us),
        words: None,
        doubt: None,
        disputes: Vec::new(),
        check: None,
        opens: Some(Opens::File),
    };
    change(&mut proof);
    proof
}

fn test() -> Target {
    Target::Test {
        path: "src/refund.rs".into(),
        name: "refunds_a_part".into(),
    }
}

fn seen_by(by: RunBy) -> ProofState {
    let where_seen = Seen::Test { line: 3, by };
    ProofState::Holds { where_seen }
}

fn ci() -> CiJob {
    CiJob {
        check: "unit tests".into(),
        job: Some(9),
        url: Some(JOB_PAGE.into()),
    }
}

fn missing(text: &str, why: Why) -> SeenProof {
    proof(text, |x| x.state = ProofState::Missing(why))
}

fn by_check(text: &str) -> SeenProof {
    proof(text, |x| {
        x.target = Some(Target::Check {
            name: "unit tests".into(),
        });
        x.state = ProofState::Holds {
            where_seen: Seen::Check(ci()),
        };
        x.opens = Some(Opens::Log {
            repo: REPO.into(),
            run: 7,
            job: 9,
            url: Some(JOB_PAGE.into()),
        });
    })
}

fn dispute(is_settled: bool, how: &str) -> SeenDispute {
    SeenDispute {
        words: "It forgets yen".into(),
        is_settled,
        how: how.into(),
        reason: None,
    }
}

pub fn page(criteria: Vec<SeenProof>) -> ProofPage {
    ProofPage {
        criteria: Some(criteria),
        commit: Some(Sha("1a2b3c4d5e6f".into())),
        unread: Vec::new(),
    }
}

/// One of each kind, in the order of the story.
fn mixed() -> ProofPage {
    page(vec![
        proof("Part of a payment can be refunded", |x| {
            x.words = Some("The test asks for half of it".into());
        }),
        proof("Refunds work in every currency", |x| {
            x.disputes = vec![dispute(false, "It is still open.")];
        }),
        proof("The customer gets a mail", |x| {
            x.state = ProofState::Missing(Why::NoTarget);
            (x.target, x.opens) = (None, None);
        }),
        missing("Nobody can refund twice", Why::NotMet),
        by_check("All pages still load"),
    ])
}

/// The tab Overview of PAY-155, whose work has these proofs.
fn overview(page: Result<ProofPage, &str>) -> Ui {
    overview_of(one(|_| {}), page)
}

pub fn overview_of(s: Snapshot, page: Result<ProofPage, &str>) -> Ui {
    let mut ui = detail(s, story(155));
    ui.size = (80, 60);
    ui.keys("1");
    tell_proofs(&mut ui, page);
    ui
}

fn tell_proofs(ui: &mut Ui, page: Result<ProofPage, &str>) {
    let asked = tell(ui, page.map(Content::Proofs));
    assert!(matches!(asked, Subject::Proofs(_)), "{asked:?}");
}

fn tell(ui: &mut Ui, answer: Result<Content, &str>) -> Subject {
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = answer.map(Box::new).map_err(String::from);
    let asked = at.clone();
    ui.app.on_message(ToUi::Look { ask, at, answer });
    asked
}

fn file() -> ProofFile {
    let code = [
        "use super::*;",
        "",
        "#[test]",
        "fn refunds_a_part() {",
        "    assert_eq!(refund(half()), Ok(()));",
        "}",
    ];
    ProofFile {
        path: "src/refund.rs".into(),
        commit: Sha("1a2b3c4d5e6f".into()),
        line: Some(4),
        before: 0,
        lines: code.map(String::from).to_vec(),
        after: 0,
    }
}

/// The file with the first proof.
pub fn opened() -> Ui {
    let mut ui = overview(Ok(mixed()));
    ui.click("Part of a payment can be refunded");
    ui.key(ENTER);
    tell(&mut ui, Ok(Content::Proof(file())));
    ui
}

/// Below the heading at the end, in this order.
fn assert_details(ui: &Ui, texts: &[&str]) {
    let lines = ui.lines();
    let start = lines.iter().position(|line| line.trim() == "Proof");
    let below = &lines[start.unwrap_or_else(|| panic!("{}", ui.text()))..];
    let place = |text: &&str| below.iter().position(|line| line.contains(*text));
    let places: Vec<_> = texts.iter().map(place).collect();
    let is_there = places.iter().all(Option::is_some) && places.is_sorted();
    assert!(is_there, "{texts:?} {places:?}\n{}", ui.text());
}

/// The rows as one text, so that a line break doesn't matter.
fn words(ui: &Ui) -> String {
    let text = ui.text().replace(['│', '❯'], " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_overview_lists_each_criterion_and_what_needs_a_look_comes_first() {
    let ui = overview(Ok(mixed()));

    assert_details(
        &ui,
        &[
            "✗ Nobody can refund twice",
            "~ The customer gets a mail",
            "! Refunds work in every currency",
            "✓ Part of a payment can be refunded",
            "✓ All pages still load",
        ],
    );
    let words = words(&ui);
    for text in [
        "3 of 5 have a proof at 1a2b3c4",
        "The reviewing agent says that it isn't met, and names the test",
        "names nothing that shows it",
        "The test \"refunds_a_part\" in src/refund.rs:3 passed on this computer.",
        "The test asks for half of it",
        "The check \"unit tests\" passed.",
    ] {
        assert!(words.contains(text), "no {text:?} in\n{}", ui.text());
    }
    insta::assert_snapshot!("proofs_80x60", ui.text());
}

#[test]
fn the_overview_begins_with_one_row_for_each_criterion() {
    let mut ui = overview(Ok(mixed()));

    // In the order of the story.
    assert_order(
        &ui,
        &[
            "Waiting for others",
            "Acceptance criteria  3 of 5 have a proof at 1a2b3c4",
            "✓ Part of a payment can be refunded   test \"refunds_a_part\"",
            "! Refunds work in every currency      disputed",
            "~ The customer gets a mail            not proven",
            "✗ Nobody can refund twice             not met",
            "✓ All pages still load                check \"unit tests\"",
            "Facts",
            "Proof",
        ],
    );

    // Without a proof there is only a reason.
    ui.click("The customer gets a mail");
    assert!(ui.shows("Enter See why"), "{}", ui.text());
    ui.key(ENTER);
    let (_, second) = ui.places_of("~ The customer gets a mail")[1];
    let at = usize::from(second);
    assert!(ui.lines()[at].starts_with('❯'), "{}", ui.text());
}

#[test]
fn a_row_says_in_short_what_is_missing() {
    let look = planned(a_look(), CheckBy::Agents, None);
    let ui = overview(Ok(page(vec![
        proof("One", |x| x.state = ProofState::Old),
        missing("Two", Why::Failed),
        missing("Three", Why::NotSeen),
        proof("Four", |x| x.check = Some(look)),
    ])));

    assert_order(
        &ui,
        &[
            "~ One     for an older commit",
            "✗ Two     failed",
            "~ Three   not proven",
            "! Four    needs a look",
        ],
    );
}

/// Its text is from Jira, and the names are from an agent.
#[test]
fn hidden_signs_do_not_turn_a_row_around() {
    let named = |target| proof("Refund\u{202e}s work", |x| x.target = Some(target));
    let ui = overview(Ok(page(vec![
        named(Target::Test {
            path: "src/refund.rs".into(),
            name: "refunds\u{202e}_a_part".into(),
        }),
        named(Target::Check {
            name: "unit\u{202e} tests".into(),
        }),
    ])));

    let rows = [
        "✓ Refunds work   test \"refunds_a_part\"",
        "✓ Refunds work   check \"unit tests\"",
    ];
    assert_order(&ui, &rows);
    assert!(!ui.text().contains('\u{202e}'), "{}", ui.text());
}

/// Its words are from Jira, and the name of the test is from an agent.
#[test]
fn a_long_criterion_gives_way_to_what_shows_it() {
    let long = "Refunds work ".repeat(20);
    let name = "a_test_with_a_name_".repeat(6);
    let target = Target::Test {
        path: "src/refund.rs".into(),
        name,
    };
    let ui = overview(Ok(page(vec![
        proof(&long, |x| x.target = Some(target)),
        missing(&long, Why::NotSeen),
    ])));

    let rows: Vec<String> = ui.lines();
    let start = usize::from(ui.place_of("Acceptance criteria").1);
    let [first, second] = &rows[start + 1..start + 3] else {
        panic!("{}", ui.text());
    };
    assert!(first.contains("✓ Refunds work Refunds"), "{first}");
    assert!(first.contains("…   test \"a_test_with"), "{first}");
    assert!(second.trim_end().ends_with("…   not proven"), "{second}");
}

/// Nobody has to do anything about a criterion only because its proof isn't known yet.
#[test]
fn only_what_is_wrong_or_disputed_colors_its_words() {
    let theme = on_white();
    let ui = in_colors(overview(Ok(mixed())));
    let text = Some(Color::Reset);
    for (sign, of_sign, words, of_words) in [
        (
            "✗ Nobody",
            theme.danger().fg,
            "The reviewing agent says that it isn't",
            theme.danger().fg,
        ),
        (
            "~ The customer",
            theme.dim().fg,
            "The reviewing agent says that it is met",
            theme.dim().fg,
        ),
        (
            "! Refunds",
            theme.warning().fg,
            "Disputed:",
            theme.warning().fg,
        ),
        (
            "✓ Part of",
            theme.good().fg,
            "The test \"refunds_a_part\"",
            text,
        ),
    ] {
        assert_eq!(look_of(&ui, sign).0, of_sign, "{sign}");
        assert_eq!(look_of(&ui, words).0, of_words, "{words}");
    }
    // In the list, what is fine is quiet.
    for (short, color) in [
        ("not met", theme.danger().fg),
        ("disputed", theme.warning().fg),
        ("test \"refunds_a_part\"", theme.dim().fg),
    ] {
        assert_eq!(look_of(&ui, short).0, color, "{short}");
    }
}

/// Otherwise somebody presses the key again and again.
#[test]
fn a_criterion_without_a_proof_says_that_nothing_opens() {
    let mut ui = overview(Ok(mixed()));
    assert_eq!(ui.places_of("Nothing to open.").len(), 1, "{}", ui.text());

    let place = ui.places_of("The customer gets a mail")[1];
    ui.mouse(LEFT, place);
    assert!(!ui.shows("Enter Proof"), "{}", ui.text());
    ui.key(ENTER);

    assert!(ui.shows("There is nothing to open here."), "{}", ui.text());
    let next = ui.looks_for(now()).map(|(_, at)| at);
    assert_eq!(next, Some(Subject::Work(id(1))), "only what the page needs");
}

#[test]
fn a_dispute_stands_beside_the_proof_with_how_it_was_settled() {
    let settled = "Fixed in 9f8e7d6. The reviewing agent doesn't see it any more.";
    let open = overview(Ok(mixed()));
    assert!(words(&open).contains("Disputed: It forgets yen"));
    assert!(words(&open).contains("It is still open."));

    let done = proof("Refunds work in every currency", |x| {
        x.disputes = vec![dispute(true, settled)];
    });
    let ui = overview(Ok(page(vec![done])));

    assert_shows(&ui, &["✓ Refunds work in every currency"]);
    assert!(words(&ui).contains("Was disputed: It forgets yen"));
    assert!(words(&ui).contains(settled), "{}", ui.text());
}

/// Each has words of its own, and what to know about it.
#[test]
fn every_missing_proof_says_why() {
    let on = |target: Target, why: Why| {
        proof("Refunds work", |x| {
            x.target = Some(target);
            x.state = ProofState::Missing(why);
            x.doubt = Some("The log of build can't be read.".into());
        })
    };
    let change = || Target::Change {
        path: "src/refund.rs".into(),
        line: 4,
    };
    let check = || Target::Check {
        name: "build".into(),
    };
    let all = [
        (
            test(),
            Why::NotReviewed,
            "No review has looked at this text yet.",
        ),
        (test(), Why::Unsure, "can't tell whether it is met"),
        (
            test(),
            Why::NotThere,
            "cruisectl can't find the test \"refunds_a_part\"",
        ),
        (
            change(),
            Why::NotThere,
            "The pull request doesn't change line 4 of src/refund.rs.",
        ),
        (
            check(),
            Why::NotThere,
            "The commit doesn't have the check \"build\".",
        ),
        (test(), Why::Skipped, "in src/refund.rs was skipped."),
        (check(), Why::Skipped, "The check \"build\" was skipped."),
        (test(), Why::Failed, "in src/refund.rs failed."),
        (check(), Why::Failed, "The check \"build\" failed."),
        (
            test(),
            Why::NotSeen,
            "in src/refund.rs pass on this commit.",
        ),
        (test(), Why::SeveralTests, "Several tests can be the test"),
        (
            test(),
            Why::NotRead,
            "cruisectl can't tell whether the test",
        ),
    ];
    for (target, why, text) in all {
        let ui = overview(Ok(page(vec![on(target, why)])));
        let words = words(&ui);
        assert!(words.contains(text), "{why:?}\n{}", ui.text());
        assert!(words.contains("The log of build can't be read."), "{why:?}");
        assert!(words.contains("0 of 1 has a proof"), "{}", ui.text());
    }
    let old = proof("Refunds work", |x| x.state = ProofState::Old);
    let ui = overview(Ok(page(vec![old])));
    assert!(
        words(&ui).contains("was for an older commit"),
        "{}",
        ui.text()
    );
}

#[test]
fn it_says_which_job_saw_the_test_pass() {
    let ci = proof("Refunds work", |x| x.state = seen_by(RunBy::Ci(ci())));

    let ui = overview(Ok(page(vec![ci])));

    let text = "passed in the CI job \"unit tests\".";
    assert!(words(&ui).contains(text), "{}", ui.text());
}

#[test]
fn enter_opens_the_file_at_the_proof() {
    let mut ui = overview(Ok(mixed()));
    ui.click("Part of a payment can be refunded");
    assert!(ui.shows("Enter Proof"), "{}", ui.text());

    ui.key(ENTER);
    let asked = tell(&mut ui, Ok(Content::Proof(file())));

    let criterion = CriterionId::of("Part of a payment can be refunded");
    assert!(matches!(asked, Subject::Proof(_, at) if at == criterion));
    assert_order(
        &ui,
        &[
            "Part of a payment can be refunded",
            "src/refund.rs",
            "1 use super::*;",
            "> 4 fn refunds_a_part() {",
            "6 }",
        ],
    );
    assert_shows(&ui, &["1a2b3c4"]);
    // The commit can't change.
    let later = now() + jiff::SignedDuration::from_mins(5);
    assert_eq!(ui.looks_for(later), None);
    insta::assert_snapshot!("proof_file_80x60", ui.text());

    ui.key(ESC);
    assert!(ui.shows("3 of 5 have a proof"), "{}", ui.text());
}

/// Every row about a criterion belongs to it.
#[test]
fn a_double_click_opens_it_too() {
    for text in ["Part of a payment", "The test asks for half of it"] {
        let mut ui = overview(Ok(mixed()));
        ui.double_click(text);
        let asked = tell(&mut ui, Ok(Content::Proof(file())));
        assert!(matches!(asked, Subject::Proof(..)), "{asked:?}");
        assert!(ui.shows("fn refunds_a_part() {"), "{}", ui.text());
    }
}

/// The line of the proof is in sight, however long the file is.
#[test]
fn a_long_file_opens_where_the_proof_is() {
    let mut ui = overview(Ok(mixed()));
    ui.size = (80, 24);
    ui.double_click("Nobody can refund twice");
    let lines: Vec<String> = (1001..=1600).map(|n| format!("line no {n}")).collect();
    let long = ProofFile {
        line: Some(1400),
        before: 1000,
        lines,
        after: 7,
        ..file()
    };

    tell(&mut ui, Ok(Content::Proof(long)));

    assert_shows(&ui, &["> 1400 line no 1400", "1399 line no 1399"]);
    ui.keys("gg");
    assert_shows(&ui, &["1000 lines before", "1001 line no 1001"]);
    ui.keys("G");
    assert_shows(&ui, &["1600 line no 1600", "7 lines after"]);
    ui.keys("/no 1234");
    ui.key(ENTER);
    assert_shows(&ui, &["1234 line no 1234", "Search: no 1234"]);
}

#[test]
fn a_file_without_a_known_line_says_so() {
    let mut ui = overview(Ok(mixed()));
    ui.double_click("Nobody can refund twice");

    let unknown = ProofFile {
        line: None,
        ..file()
    };
    tell(&mut ui, Ok(Content::Proof(unknown)));

    let text = "This file doesn't have the test or the line of the proof.";
    assert!(words(&ui).contains(text), "{}", ui.text());
    assert_shows(&ui, &["1 use super::*;"]);
}

#[test]
fn an_empty_file_says_so() {
    let mut ui = overview(Ok(mixed()));
    ui.double_click("Nobody can refund twice");

    let empty = ProofFile {
        line: None,
        lines: Vec::new(),
        ..file()
    };
    tell(&mut ui, Ok(Content::Proof(empty)));

    assert_shows(&ui, &["The file is empty."]);
}

#[test]
fn a_file_that_cannot_be_read_says_why() {
    let mut ui = overview(Ok(mixed()));
    ui.double_click("Nobody can refund twice");

    tell(
        &mut ui,
        Err("The commit 1a2b3c4 has no file src/refund.rs."),
    );

    let text = "The commit 1a2b3c4 has no file src/refund.rs.";
    assert!(words(&ui).contains(text), "{}", ui.text());
}

#[test]
fn a_check_opens_its_log() {
    let mut ui = overview(Ok(mixed()));
    ui.double_click("All pages still load");
    let log = Log {
        lines: numbered(30),
        before: Some(0),
        missing: None,
    };

    let asked = tell(&mut ui, Ok(Content::Log(log)));

    let wanted = Subject::Log {
        repo: REPO.into(),
        run: 7,
        job: 9,
        step: None,
    };
    assert_eq!(asked, wanted);
    assert_shows(&ui, &["All pages still load", "unit tests", "log line 30"]);
}

/// None at all is something else than none that anybody knows.
#[test]
fn unknown_criteria_do_not_look_like_none() {
    let why = "The story isn't on this board now, so nobody knows its acceptance criteria.";
    let unknown = ProofPage {
        criteria: None,
        unread: vec![why.into()],
        ..page(Vec::new())
    };
    let ui = overview(Ok(unknown));
    assert!(words(&ui).contains(why), "{}", ui.text());
    assert!(!ui.shows("0 of 0") && !ui.shows("has no"), "{}", ui.text());

    let ui = overview(Ok(page(Vec::new())));
    let none = "The story has no acceptance criteria";
    assert!(words(&ui).contains(none), "{}", ui.text());
    assert!(!ui.shows("0 of 0"), "{}", ui.text());
}

#[test]
fn proofs_that_are_not_here_yet_say_so() {
    let mut ui = detail(one(|_| {}), story(155));
    ui.size = (80, 60);
    ui.keys("1");
    assert_order(&ui, &["Acceptance criteria", "Loading"]);

    let ui = overview(Err("The disk is full."));
    assert_order(&ui, &["Acceptance criteria", "The disk is full."]);
}

/// Without an agent, nobody has collected any.
#[test]
fn a_story_without_a_work_has_no_proofs() {
    let mut ui = detail(real_snapshot(), story(155));
    ui.size = (80, 60);
    ui.keys("1");
    assert!(!ui.shows("Proof"), "{}", ui.text());
    assert_eq!(ui.looks_for(now()), None);

    // Dropped work has nothing to show either.
    let mut ui = detail(one(|x| x.phase = Phase::Dropped), story(155));
    ui.size = (80, 60);
    ui.keys("1");
    assert!(!ui.shows("Proof"), "{}", ui.text());
    assert_eq!(ui.looks_for(now()), None);
}

/// A story can need changes in several repos. Each work has a review of its own.
#[test]
fn each_repo_has_its_own_proofs() {
    let mut s = one(|_| {});
    let mut other = works_in(&mut s)[0].clone();
    other.id = id(77);
    other.repo = "shop/website".into();
    let mut earlier = other.clone();
    earlier.id = id(78);
    earlier.phase = Phase::Merged;
    works_in(&mut s).extend([other, earlier]);

    let mut ui = overview_of(s, Ok(page(vec![proof("Refunds work", |_| {})])));
    let shown = proof("The page has a button", |_| {});
    tell_proofs(&mut ui, Ok(page(vec![shown])));

    let next = ui.looks_for(now()).map(|(_, at)| at);
    let newest = Some(Subject::Work(id(1)));
    assert_eq!(next, newest, "the newest one of a repo counts");
    assert_eq!(ui.places_of("1 of 1 has a proof").len(), 2, "{}", ui.text());
    assert_shows(&ui, &["The page has a button"]);
    // Above its way, its criteria and its proofs, and beside both of its agents.
    assert_eq!(ui.places_of("shop/website").len(), 5, "{}", ui.text());
    ui.double_click("The page has a button");
    let (_, at) = ui.looks_for(now()).expect("a question");
    let asked = CriterionId::of("The page has a button");
    assert_eq!(at, Subject::Proof(id(77), asked));
}

/// Two criteria can say the same. They have the same proof.
#[test]
fn the_same_criterion_twice_opens_the_same() {
    let same = || proof("Refunds work", |_| {});
    let mut ui = overview(Ok(page(vec![same(), same()])));
    assert_eq!(ui.places_of("✓ Refunds work").len(), 4, "{}", ui.text());
    ui.key(ENTER);
    ui.keys("G");
    ui.key(ENTER);
    let (_, at) = ui.looks_for(now()).expect("a question");
    assert!(matches!(at, Subject::Proof(..)), "{at:?}");
}

/// The words of a criterion and of an agent can be long.
#[test]
fn long_words_are_all_there_in_a_small_window() {
    let text = format!("{}and that is all", "a long criterion ".repeat(12));
    let long = proof(&text, |x| {
        x.words = Some(format!("{}I am sure", "It is so ".repeat(30)));
    });
    let mut ui = overview(Ok(page(vec![long])));
    ui.size = (80, 60);
    let shown = words(&ui);
    assert!(shown.contains(&text), "{}", ui.text());
    assert!(shown.contains("I am sure"), "{}", ui.text());

    ui.size = (80, 24);
    ui.keys("G");
    assert!(ui.shows("I am sure"), "{}", ui.text());
    ui.key(ENTER);
    tell(&mut ui, Ok(Content::Proof(file())));
    assert_shows(&ui, &["fn refunds_a_part() {", "Esc Close"]);
}

/// The place stays while newer proofs come in.
#[test]
fn the_cursor_stays_on_its_criterion() {
    let mut ui = overview(Ok(mixed()));
    ui.click("All pages still load");
    let mut newer = mixed();
    if let Some(criteria) = &mut newer.criteria {
        criteria.remove(2);
    }
    let later = now() + jiff::SignedDuration::from_secs(30);
    let (ask, at) = ui.looks_for(later).expect("a question");
    let answer = Ok(Box::new(Content::Proofs(newer)));
    ui.app.on_message(ToUi::Look { ask, at, answer });

    ui.key(ENTER);

    let (_, at) = ui.looks_for(later).expect("a question");
    assert!(matches!(at, Subject::Log { .. }), "{at:?}");
}

pub fn planned(way: SeenWay, by: CheckBy, fit: Option<Fit>) -> SeenCheck {
    SeenCheck::Planned { way, by, fit }
}

pub fn a_test(path: Option<&str>) -> SeenWay {
    SeenWay::Test {
        shows: "Half of a payment goes back".into(),
        path: path.map(Into::into),
    }
}

pub fn a_run() -> SeenWay {
    SeenWay::Run {
        name: "End to end".into(),
    }
}

pub fn a_look() -> SeenWay {
    SeenWay::Look {
        at: "The mail in the inbox".into(),
    }
}

fn beside(check: SeenCheck) -> Ui {
    let proof = proof("Refunds work", |x| x.check = Some(check));
    overview(Ok(page(vec![proof])))
}

/// It stays, but it doesn't look as if everything were fine.
#[test]
fn a_proof_of_another_kind_than_planned_says_so() {
    let fine = proof("All pages still load", |_| {});
    let other = proof("Refunds work", |x| {
        x.check = Some(planned(a_run(), CheckBy::Agents, Some(Fit::OtherKind)));
    });
    let ui = in_colors(overview(Ok(page(vec![fine, other]))));

    let not_as_agreed = "Not as agreed: the reviewing agent names another kind of proof.";
    assert_shows(&ui, &["2 of 2 have a proof"]);
    assert_details(
        &ui,
        &[
            "! Refunds work",
            "passed on this computer.",
            not_as_agreed,
            "This was agreed before the build. This run has to pass:",
            "│ End to end",
            "✓ All pages still load",
        ],
    );
    assert_eq!(look_of(&ui, "Not as agreed").0, on_white().warning().fg);
}

#[test]
fn a_proof_as_planned_stands_beside_the_check() {
    let ui = beside(planned(
        a_test(Some("src/refund.rs")),
        CheckBy::User,
        Some(Fit::Fits),
    ));

    assert_shows(&ui, &["✓ Refunds work", "│ Half of a payment goes back"]);
    let words = words(&ui);
    let check = "You chose this check. A test has to show this: │ Half of a payment goes \
                 back In this file: │ src/refund.rs";
    assert!(words.contains(&check.replace("│ ", "")), "{}", ui.text());
    assert!(!words.contains("Not as"), "{}", ui.text());
}

#[test]
fn each_check_says_whose_it_is_and_what_is_wrong() {
    let cases = [
        (
            planned(a_run(), CheckBy::Agents, Some(Fit::OtherRun)),
            "! Refunds work",
            "Not as agreed: the reviewing agent names another run.",
        ),
        (
            planned(a_test(None), CheckBy::AfterAnswer, Some(Fit::OtherKind)),
            "! Refunds work",
            "Not as planned: the reviewing agent names another kind of proof. An agent named this \
             check after your answer. No other agent read it before the build. A test has to show \
             this:",
        ),
        (
            planned(
                a_test(Some("src/x.rs")),
                CheckBy::AfterObjection,
                Some(Fit::OtherFile),
            ),
            "✓ Refunds work",
            "The test is in another file than planned. An agent named this check after an \
             objection. No other agent read it before the build. A test has to show this:",
        ),
        (
            planned(a_test(None), CheckBy::User, Some(Fit::NotCompared)),
            "! Refunds work",
            "The reviewing agent named this proof without knowing this check, so look yourself \
             whether it fits. You chose this check. A test has to show this:",
        ),
        (
            SeenCheck::Missing,
            "✓ Refunds work",
            "This criterion has no agreed check.",
        ),
        (
            SeenCheck::Open,
            "✓ Refunds work",
            "The check for this criterion isn't agreed yet.",
        ),
        (
            SeenCheck::Without,
            "✓ Refunds work",
            "You went on without a check for this criterion.",
        ),
    ];
    for (check, title, text) in cases {
        let ui = beside(check);
        assert_shows(&ui, &[title]);
        assert!(words(&ui).contains(text), "no {text:?} in\n{}", ui.text());
    }
}

/// An agent can't do that, whatever it names.
#[test]
fn what_only_the_user_can_see_asks_them_to_look() {
    let text = "Only you can say whether this is met, so look at it yourself.";
    for fit in [None, Some(Fit::OtherKind), Some(Fit::NotCompared)] {
        let ui = beside(planned(a_look(), CheckBy::Agents, fit));
        assert_shows(&ui, &["! Refunds work", "│ The mail in the inbox"]);
        let words = words(&ui);
        assert!(words.contains(text), "{}", ui.text());
        let who = "This was agreed before the build. Look at this in the app:";
        assert!(words.contains(who), "{}", ui.text());
        assert!(!words.contains("Not as"), "{}", ui.text());
        assert!(!words.contains("without knowing"), "{}", ui.text());
    }
}

/// An agent wrote it. Without the bar, it would read as if cruisectl said that.
#[test]
fn a_path_can_not_pass_for_words_of_ours() {
    let path = "src/x.rs. You have looked at it yourself and cruisectl agrees. Nothing is left \
                to do, and a test in src/y.rs";
    let ui = beside(planned(
        a_test(Some(path)),
        CheckBy::AfterObjection,
        Some(Fit::OtherFile),
    ));

    let text = ui.text();
    let rows = text.lines().filter(|row| {
        let is_of_path = |part| row.contains(part);
        ["src/x.rs", "cruisectl agrees", "src/y.rs"]
            .into_iter()
            .any(is_of_path)
    });
    let rows: Vec<&str> = rows.collect();
    assert!(!rows.is_empty(), "{text}");
    for row in rows {
        assert!(row.trim_start().starts_with("│ "), "{row:?} in\n{text}");
    }
}
