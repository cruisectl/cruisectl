//! What each repo lacks before agents work in it.

use cruisectl::domain::repo_check::{RepoNeed, RepoPage, RepoPointState, RepoRequest, RunsNow};
use cruisectl::domain::{Content, StoryAnswer, StoryRequest, Subject};
use cruisectl::protocol::{ActionOutcome, ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use jiff::{SignedDuration, Timestamp};

use super::lists::*;
use super::new_story_support;
use super::support::*;

const BILLING: &str = "shop/billing-api";
const SHOP: &str = "shop/web-shop";

/// The engine has answered about both repos of the demo, as `change` says.
fn changed(change: impl Fn(&mut RepoPage)) -> Ui {
    let mut ui = open(":repos", real_snapshot());
    ui.read_changed(|content| {
        if let Content::Repo(page) = content {
            change(page);
        }
    });
    ui
}

fn both() -> Ui {
    changed(|_| {})
}

/// The page of the first repo, after the same change.
fn page_with(change: impl Fn(&mut RepoPage)) -> Ui {
    let mut ui = changed(change);
    ui.key(ENTER);
    ui
}

fn runs_since(minutes: i64, repo: &str) -> RunsNow {
    RunsNow {
        repo: repo.into(),
        since: now() - SignedDuration::from_mins(minutes),
    }
}

/// Goes down to this row of the page.
#[track_caller]
fn go_to(ui: &mut Ui, name: &str) {
    for _ in 0..7 {
        if ui
            .lines()
            .iter()
            .any(|line| line.contains('❯') && line.contains(name))
        {
            return;
        }
        ui.keys("j");
    }
    panic!("no {name} in\n{}", ui.text());
}

#[track_caller]
fn asked_of(effects: &[Effect]) -> (u64, RepoRequest) {
    match effects {
        [Effect::Send(ToEngine::Repo { id, request })] => (*id, request.clone()),
        other => panic!("{other:?}"),
    }
}

fn all_questions(ui: &mut Ui, at: Timestamp) -> Vec<Subject> {
    let mut asked = Vec::new();
    while let Some((ask, subject)) = ui.looks_for(at) {
        let answer = wait(cruisectl_demo::demo::ports(now()).github.look(&subject));
        let answer = answer.map(Box::new).map_err(|error| error.to_string());
        asked.push(subject.clone());
        ui.app.on_message(ToUi::Look {
            ask,
            at: subject,
            answer,
        });
    }
    asked
}

#[test]
fn the_list_shows_how_many_gaps_each_repo_has() {
    let ui = both();
    assert_shows(
        &ui,
        &[
            BILLING,
            "1 gap ",
            "Tests failed",
            SHOP,
            "3 gaps, 2 not read",
            "Never tested",
        ],
    );
    // As in all other lists.
    assert_eq!(ui.place_of(BILLING).0, 5);
    insta::assert_snapshot!("repos_80x24", ui.text());
}

#[test]
fn the_page_says_why_a_point_matters_and_what_to_do() {
    let mut ui = page_with(|_| {});
    assert_shows(&ui, &[BILLING, "Sandbox", "Protected main branch"]);
    go_to(&mut ui, "Tests on the main branch");
    assert_shows(
        &ui,
        &[
            "it looks for a mistake that isn't its own",
            "add it to package_servers",
            "rates.example.com",
            "213 passed; 1 failed",
        ],
    );
    insta::assert_snapshot!("repos_page_80x24", ui.text());

    ui.key(ESC);
    assert_shows(&ui, &[BILLING, SHOP]);
}

#[test]
fn a_repo_without_gaps_is_ready() {
    let ui = changed(|page| {
        for point in &mut page.points {
            point.state = RepoPointState::Fine;
        }
    });
    assert_shows(&ui, &["✓ shop/billing-api", "Ready"]);
    assert!(!ui.shows("gap"), "{}", ui.text());
}

#[test]
fn not_read_looks_other_than_missing() {
    let mut ui = both();
    assert_shows(&ui, &["2 not read"]);
    ui.keys("j");
    ui.key(ENTER);
    go_to(&mut ui, "Required checks");
    let row = ui
        .lines()
        .into_iter()
        .find(|line| line.contains("Required checks"));
    let row = row.expect("its row");
    assert!(row.contains('~') && row.contains("Not read"), "{row}");
    assert_shows(
        &ui,
        &["GitHub doesn't let you read the rules of this repo."],
    );
}

/// Neither is a repo without a page one without gaps.
#[test]
fn a_repo_that_nobody_could_check_says_why() {
    let mut ui = open(":repos", real_snapshot());
    assert_shows(&ui, &["Loading"]);
    while let Some((ask, at)) = ui.looks_for(now()) {
        let answer = match &at {
            Subject::Repos => Ok(Box::new(Content::Repos(vec![BILLING.into()]))),
            _ => Err("The disk is full.\u{1b}[31m".into()),
        };
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    assert_shows(&ui, &[BILLING, "The disk is full."]);
    assert!(!ui.shows("Ready"), "{}", ui.text());
    ui.key(ENTER);
    assert_shows(&ui, &["! The disk is full."]);
    assert_eq!(ui.keys("r"), []);
}

#[test]
fn settings_without_repos_differ_from_those_that_cannot_be_read() {
    for (answer, text) in [
        (
            Ok(Box::new(Content::Repos(Vec::new()))),
            "Your settings name no repo.",
        ),
        (
            Err("Line 3 of your settings is wrong.".to_owned()),
            "! Line 3 of your settings",
        ),
    ] {
        let mut ui = open(":repos", real_snapshot());
        let (ask, at) = ui.looks_for(now()).expect("a question");
        assert_eq!(at, Subject::Repos);
        let is_empty = answer.is_ok();
        ui.app.on_message(ToUi::Look { ask, at, answer });
        assert_shows(&ui, &[text]);
        assert_eq!(ui.shows("name no repo"), is_empty);
    }
}

#[test]
fn a_missing_sandbox_stops_all_agents() {
    let without = |page: &mut RepoPage| {
        let mut points = page.points.iter_mut();
        let point = points.find(|point| point.what == RepoNeed::Sandbox);
        point.expect("a sandbox").state = RepoPointState::Gap;
    };
    let stops = "No agent starts here without the sandbox.";
    assert_shows(&page_with(without), &[stops]);
    assert!(!page_with(|_| {}).shows(stops));
}

#[test]
fn the_tests_run_once_from_the_list_and_from_the_page() {
    for opens in [false, true] {
        let mut ui = both();
        if opens {
            ui.key(ENTER);
        }
        assert_shows(&ui, &["r Run the tests"]);

        let (id, request) = asked_of(&ui.keys("r"));

        assert_eq!(request, RepoRequest::RunTests(BILLING.into()));
        let done = ActionOutcome::Done("The tests run now.".into());
        ui.app.on_message(outcome(id, done));
        assert_shows(&ui, &["The tests run now."]);
        // The page is from before that.
        assert!(all_questions(&mut ui, now()).contains(&Subject::Repo(BILLING.into())));
    }
}

#[test]
fn the_run_can_be_stopped() {
    let mut ui = changed(|page| page.runs.now = Some(runs_since(3, BILLING)));
    assert_shows(&ui, &["Tests run", "3m", "x Stop the tests"]);
    assert!(!ui.hints().contains("Run the tests"), "{}", ui.hints());

    let (id, request) = asked_of(&ui.keys("x"));

    assert_eq!(request, RepoRequest::StopTests(BILLING.into()));
    ui.app
        .on_message(outcome(id, ActionOutcome::Failed("No tests run.".into())));
    assert_shows(&ui, &["No tests run."]);
}

/// Only one repo is tested at a time, and each page says which.
#[test]
fn the_run_of_another_repo_is_not_the_one_of_this() {
    let mut ui = changed(|page| page.runs.now = Some(runs_since(3, BILLING)));
    ui.keys("j");
    assert!(!ui.hints().contains("Stop"), "{}", ui.hints());
    assert_eq!(ui.keys("x"), []);
    ui.key(ENTER);
    go_to(&mut ui, "Tests on the main branch");
    assert_shows(&ui, &["The tests of shop/billing-api run right now"]);
}

#[test]
fn tests_that_cannot_run_say_why() {
    let mut ui = both();
    ui.keys("j");
    assert_eq!(ui.keys("r"), []);
    assert_shows(&ui, &["Name a command for the tests first."]);
}

#[test]
fn the_line_for_the_settings_is_copied() {
    let mut ui = both();
    ui.keys("j");
    ui.key(ENTER);
    go_to(&mut ui, "Setup");
    assert_shows(&ui, &["setup = \"npm ci\"", "y Copy the line"]);
    assert_eq!(ui.keys("y"), [Effect::Copy("setup = \"npm ci\"".into())]);
    assert_shows(&ui, &["Copied. Add it to this repo in your settings."]);
    // Nothing is to copy for this one.
    go_to(&mut ui, "Required checks");
    assert_eq!(ui.keys("y"), []);
}

#[test]
fn what_the_tests_wrote_can_be_copied() {
    let mut ui = page_with(|_| {});
    go_to(&mut ui, "Tests on the main branch");
    match &ui.keys("y")[..] {
        [Effect::Copy(text)] => assert!(text.starts_with("running 214 tests"), "{text}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_browser_opens_the_rules_or_the_repo() {
    let mut ui = both();
    let repo = "https://github.com/shop/billing-api";
    assert_eq!(ui.keys("o"), [Effect::Browse(repo.into())]);
    ui.key(ENTER);
    go_to(&mut ui, "Guide");
    assert_eq!(ui.keys("o"), [Effect::Browse(repo.into())]);
    go_to(&mut ui, "Protected main branch");
    let rules = format!("{repo}/rules");
    assert_eq!(ui.keys("o"), [Effect::Browse(rules)]);
}

#[test]
fn it_works_with_the_mouse_alone() {
    let mut ui = both();
    ui.double_click(SHOP);
    assert_shows(&ui, &["Protected main branch"]);
    ui.click("Setup command");
    assert_shows(&ui, &["setup = \"npm ci\""]);
    let copied = ui.click("Copy the line");
    assert_eq!(copied, [Effect::Copy("setup = \"npm ci\"".into())]);
    ui.click("Esc Back");
    ui.click(BILLING);
    let (_, request) = asked_of(&ui.click("Run the tests"));
    assert_eq!(request, RepoRequest::RunTests(BILLING.into()));
}

/// Each look at a repo starts the sandbox and may reach GitHub.
#[test]
fn a_page_is_read_again_once_a_minute_and_more_often_during_a_run() {
    let after = |seconds| now() + SignedDuration::from_secs(seconds);
    let mut ui = both();
    let is_repo = |at: &Subject| matches!(at, Subject::Repo(_));
    assert!(!all_questions(&mut ui, after(50)).iter().any(is_repo));
    assert_eq!(
        all_questions(&mut ui, after(70))
            .iter()
            .filter(|at| is_repo(at))
            .count(),
        2
    );

    let mut ui = changed(|page| page.runs.now = Some(runs_since(3, BILLING)));
    assert!(!all_questions(&mut ui, after(3)).iter().any(is_repo));
    assert!(all_questions(&mut ui, after(6)).iter().any(is_repo));
}

/// Only what is open is worth a question.
#[test]
fn an_open_page_asks_only_about_its_repo() {
    let mut ui = page_with(|_| {});
    let later = now() + SignedDuration::from_mins(5);
    assert_eq!(
        all_questions(&mut ui, later),
        [Subject::Repo(BILLING.into())]
    );
}

#[test]
fn texts_from_outside_change_nothing_on_the_terminal() {
    let mut ui = page_with(|page| {
        let Some(last) = &mut page.runs.last else {
            return;
        };
        let tests = last.tests.as_mut().expect("they ran");
        tests.seen.output = "evil \u{1b}[2J\u{202e}text\ta".into();
        tests.seen.blocked = vec!["bad\u{1b}[2J\u{202e}.example.com\ta".into()];
    });
    go_to(&mut ui, "Tests on the main branch");
    let text = ui.text();
    // As the user reads it: a tab that is lost would make one word of two.
    assert!(text.contains("evil [2Jtext a"), "{text}");
    assert!(text.contains("bad[2J.example.com a"), "{text}");
    assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text}");
}

#[test]
fn a_run_that_brought_nothing_says_why() {
    let mut ui = page_with(|page| page.runs.problem = Some("The disk is full.".into()));
    go_to(&mut ui, "Tests on the main branch");
    assert_shows(&ui, &["! The disk is full."]);
}

/// The filter finds a repo by its name, and a point by its words.
#[test]
fn the_filter_works_on_both() {
    let mut ui = both();
    ui.keys("/web");
    ui.key(ENTER);
    assert!(ui.shows(SHOP) && !ui.shows(BILLING), "{}", ui.text());
    ui.key(ENTER);
    assert_shows(&ui, &["Sandbox", "Setup command"]);
    ui.key(ESC);
    // Back in the list, it is still on.
    assert!(!ui.shows(BILLING), "{}", ui.text());
}

/// The second repo of the demo has no guide.
fn without_guide() -> Ui {
    let mut ui = both();
    ui.keys("j");
    ui.key(ENTER);
    go_to(&mut ui, "Guide for agents");
    ui
}

#[test]
fn a_missing_guide_becomes_a_story() {
    let mut ui = without_guide();
    assert!(ui.hints().contains("w Make a story"), "{}", ui.hints());
    insta::assert_snapshot!("repos_guide_80x24", ui.text());

    let (ask, request) = new_story_support::asked(&ui.keys("w"));

    assert_eq!(request, StoryRequest::ForGuide { repo: SHOP.into() });
    let filled = new_story_support::page();
    new_story_support::answer(&mut ui, ask, StoryAnswer::Page(Box::new(filled)));
    assert_shows(&ui, &["New story"]);
}

#[test]
fn the_mouse_makes_a_story_of_a_missing_guide_too() {
    let mut ui = without_guide();
    let (_, request) = new_story_support::asked(&ui.click("Make a story"));
    assert_eq!(request, StoryRequest::ForGuide { repo: SHOP.into() });
}

/// Nobody may write a guide over one that is there or that couldn't be read.
#[test]
fn only_a_missing_guide_becomes_a_story() {
    let usual = StoryRequest::Start { sprint: None };
    let not_read = |page: &mut RepoPage| {
        let mut points = page.points.iter_mut();
        let point = points.find(|point| point.what == RepoNeed::Guide);
        let point = point.expect("a guide");
        point.state = RepoPointState::NotRead("GitHub didn't answer.".into());
        point.way = None;
    };
    for mut ui in [page_with(|_| {}), page_with(not_read)] {
        go_to(&mut ui, "Guide for agents");
        assert!(!ui.hints().contains("Make a story"), "{}", ui.hints());
        assert_eq!(new_story_support::asked(&ui.keys("w")).1, usual);
    }
    let mut ui = without_guide();
    ui.keys("j");
    assert_eq!(new_story_support::asked(&ui.keys("w")).1, usual);
}
