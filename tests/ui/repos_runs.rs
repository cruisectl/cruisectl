//! What the check of the repos says about the last run of the tests, and when they can run again.

use cruisectl::domain::repo_check::{
    BranchRules, LastRun, OtherChecks, RanPart, RepoCommands, RepoFacts, RepoGuides, RepoPage,
    RepoRequest, RepoRuns, RunsNow, UnsureRun, check,
};
use cruisectl::domain::work::{OutOfMemory, SeenTests, TestsEnd};
use cruisectl::domain::{Content, Sha, Subject};
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use jiff::{SignedDuration, Timestamp};

use super::lists::*;
use super::support::*;

const REPO: &str = "shop/pay";
const POINT: &str = "Tests on the main branch";
const MORE: &str = "A larger window shows more.";
const PASSED: Option<TestsEnd> = Some(TestsEnd::Passed);
const FAILED: Option<TestsEnd> = Some(TestsEnd::Code(1));
const NO_MEMORY: Option<TestsEnd> = Some(TestsEnd::OutOfMemory(OutOfMemory::Own {
    most_mb: 2048,
    can_grow: true,
}));

pub fn last_run(setup: Option<TestsEnd>, tests: Option<TestsEnd>) -> LastRun {
    let part = |is_setup: bool, how| RanPart {
        seconds: 94,
        seen: SeenTests {
            command: Some("npm test".into()),
            is_setup,
            how,
            output: if is_setup {
                "the setup wrote this"
            } else {
                "the tests wrote this"
            }
            .into(),
            failed_at: None,
            blocked: Vec::new(),
            is_memory_open: false,
            at: ago(60),
        },
    };
    LastRun {
        commit: Sha("4f06d3a4f06d3a4f06d3a4f06d3a4f06d3a4f06d".into()),
        at: ago(60),
        setup: setup.map(|how| part(true, how)),
        tests: tests.map(|how| part(false, how)),
    }
}

/// Of a repo that lacks nothing but a run.
fn facts() -> RepoFacts {
    RepoFacts {
        sandbox: Ok(()),
        guides: Ok(RepoGuides {
            texts: vec!["Run `npm test` before each commit.".into()],
            ..RepoGuides::default()
        }),
        commands: Ok(RepoCommands {
            has_setup: true,
            has_test: true,
        }),
        lock_files: Ok(vec!["package-lock.json".into()]),
        rules: Ok(BranchRules {
            branch: "main".into(),
            required: vec!["test".into()],
            others: OtherChecks::No,
            stops_pushes: Some(true),
            stops_overwriting: Some(true),
        }),
        main_run: Ok(None),
    }
}

fn page_of(facts: &RepoFacts, last: Option<LastRun>) -> RepoPage {
    RepoPage {
        repo: REPO.into(),
        address: Some(format!("https://github.com/{REPO}")),
        points: check(facts),
        runs: RepoRuns {
            last: last.map(Box::new),
            ..RepoRuns::default()
        },
    }
}

/// The repo lacks nothing else.
pub fn after(last: LastRun, is_old: bool) -> RepoPage {
    let main_run = Ok(Some(last.in_short(is_old)));
    page_of(
        &RepoFacts {
            main_run,
            ..facts()
        },
        Some(last),
    )
}

/// GitHub doesn't tell which commit is the newest one.
fn after_without_github(last: LastRun) -> RepoPage {
    let main_run = Err(UnsureRun::MaybeOld("GitHub can't be reached.".into()));
    page_of(
        &RepoFacts {
            main_run,
            ..facts()
        },
        Some(last),
    )
}

/// Answers all that is asked at this time. Returns how often each repo was asked for.
fn tell(ui: &mut Ui, pages: &[RepoPage], time: Timestamp) -> Vec<String> {
    let mut asked = Vec::new();
    while let Some((ask, at)) = ui.looks_for(time) {
        let content = match &at {
            Subject::Repos => Content::Repos(pages.iter().map(|page| page.repo.clone()).collect()),
            Subject::Repo(name) => {
                asked.push(name.clone());
                let page = pages.iter().find(|page| page.repo == *name);
                Content::Repo(Box::new(page.expect("a known repo").clone()))
            }
            other => panic!("{other:?}"),
        };
        let answer = Ok(Box::new(content));
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
    asked
}

fn list_of(pages: &[RepoPage]) -> Ui {
    let mut ui = open(":repos", real_snapshot());
    tell(&mut ui, pages, now());
    ui
}

/// The page of the repo, on the point about its tests.
fn open_page(page: RepoPage) -> Ui {
    let mut ui = list_of(&[page]);
    ui.key(ENTER);
    go_to(&mut ui, POINT);
    ui
}

fn row(ui: &Ui, text: &str) -> String {
    ui.lines().swap_remove(line_of(ui, text))
}

/// The next answer about the repo is this one.
fn fails(ui: &mut Ui, minutes: i64, why: &str) {
    let later = now() + SignedDuration::from_mins(minutes);
    while let Some((ask, at)) = ui.looks_for(later) {
        let answer = Err(why.to_owned());
        ui.app.on_message(ToUi::Look { ask, at, answer });
    }
}

#[track_caller]
fn asked_of(effects: &[Effect]) -> RepoRequest {
    match effects {
        [Effect::Send(ToEngine::Repo { request, .. })] => request.clone(),
        other => panic!("{other:?}"),
    }
}

/// Each commit on the main branch makes the last run an old one.
#[test]
fn only_a_run_that_passed_and_counts_now_makes_a_repo_ready() {
    for (last, is_old, summary, tests) in [
        (
            last_run(PASSED, PASSED),
            false,
            "✓ shop/pay  Ready",
            "  Tests passed",
        ),
        (
            last_run(PASSED, PASSED),
            true,
            "Test again",
            "Old: tests passed",
        ),
        (last_run(PASSED, FAILED), false, "1 gap", "  Tests failed"),
        (
            last_run(PASSED, FAILED),
            true,
            "Test again",
            "Old: tests failed",
        ),
        (
            last_run(FAILED, None),
            true,
            "Test again",
            "Old: setup failed",
        ),
        (
            last_run(None, Some(TestsEnd::Signal)),
            false,
            "Not tested",
            "  Tests ended early",
        ),
        (
            last_run(None, NO_MEMORY),
            false,
            "Not tested",
            "  Tests lacked memory",
        ),
    ] {
        let ui = list_of(&[after(last, is_old)]);
        let row = row(&ui, REPO);
        assert!(row.contains(summary) && row.contains(tests), "{row}");
        assert_eq!(row.contains("Ready"), summary.contains("Ready"), "{row}");
    }
}

#[test]
fn the_page_marks_a_result_that_does_not_count_any_more() {
    for tests in [PASSED, FAILED] {
        let ui = open_page(after(last_run(None, tests), true));
        assert!(row(&ui, POINT).contains("Old result"), "{}", ui.text());
    }
    for end in [Some(TestsEnd::Signal), NO_MEMORY] {
        let ui = open_page(after(last_run(None, end), false));
        assert!(row(&ui, POINT).contains("No result"), "{}", ui.text());
    }
}

#[test]
fn a_run_without_enough_memory_names_the_setting() {
    let ui = open_page(after(last_run(None, NO_MEMORY), false));
    assert_shows(&ui, &["ran out of memory", "2 GB", "memory_gb"]);
}

/// Nobody knows then whether it still counts.
#[test]
fn without_github_a_result_may_be_old() {
    let ui = list_of(&[after_without_github(last_run(None, PASSED))]);
    let row = row(&ui, REPO);
    assert!(row.contains("Maybe old: tests passed"), "{row}");
    assert!(!row.contains("Ready"), "{row}");
}

/// Whoever has started it hears of its end only here.
#[test]
fn a_last_try_without_a_result_is_named_in_the_list() {
    let mut page = after(last_run(None, PASSED), false);
    page.runs.problem = Some("The remote can't be reached.".into());
    let ui = list_of(&[page]);
    let row = row(&ui, REPO);
    assert!(row.contains("No new result"), "{row}");
    assert!(!row.contains("Tests passed"), "{row}");

    let mut page = page_of(&facts(), None);
    page.runs.problem = Some("The remote can't be reached.".into());
    let ui = list_of(&[page]);
    assert_shows(&ui, &["No result"]);
    assert!(!ui.shows("Never tested"), "{}", ui.text());
}

#[test]
fn each_end_of_a_run_has_its_own_words() {
    for (last, words) in [
        (
            last_run(PASSED, Some(TestsEnd::NotRun)),
            "Tests didn't start",
        ),
        (
            last_run(PASSED, Some(TestsEnd::TimeUp)),
            "Tests took too long",
        ),
        (last_run(Some(TestsEnd::NotRun), None), "Setup didn't start"),
        (
            last_run(Some(TestsEnd::TimeUp), None),
            "Setup took too long",
        ),
        (last_run(Some(TestsEnd::Signal), None), "Setup ended early"),
        (last_run(NO_MEMORY, None), "Setup lacked memory"),
    ] {
        let ui = list_of(&[after(last, false)]);
        assert_shows(&ui, &[words]);
        assert!(!ui.shows("failed"), "{}", ui.text());
    }
}

/// Such as after `test` was taken out of the settings.
#[test]
fn a_repo_with_a_last_run_was_tested() {
    let last = last_run(None, PASSED);
    let facts = RepoFacts {
        commands: Ok(RepoCommands {
            has_setup: true,
            has_test: false,
        }),
        main_run: Ok(Some(last.in_short(true))),
        ..facts()
    };
    let mut ui = list_of(&[page_of(&facts, Some(last))]);
    assert_shows(&ui, &["1 gap", "Old: tests passed"]);
    ui.key(ENTER);
    go_to(&mut ui, POINT);
    assert!(!ui.shows("Never tested"), "{}", ui.text());
    assert_shows(&ui, &["Old result", "Name a command for the tests first."]);
    assert_eq!(ui.keys("r"), []);
}

/// A run needs the sandbox and a command, and nothing of what GitHub tells.
#[test]
fn the_tests_can_run_again_without_an_answer_of_github() {
    let mut ui = open_page(after_without_github(last_run(None, FAILED)));
    assert_shows(&ui, &["r Run the tests"]);
    assert_eq!(asked_of(&ui.keys("r")), RepoRequest::RunTests(REPO.into()));

    let facts = RepoFacts {
        sandbox: Err("bwrap is missing.".into()),
        main_run: Err(UnsureRun::MaybeOld("GitHub can't be reached.".into())),
        ..facts()
    };
    let mut ui = open_page(page_of(&facts, Some(last_run(None, FAILED))));
    assert!(!ui.hints().contains("Run the tests"), "{}", ui.hints());
    assert_eq!(ui.keys("r"), []);
    assert_shows(&ui, &["Get the sandbox to work first."]);
}

/// The reason stands in the row of the command, and `r` says it too.
#[test]
fn settings_that_cannot_be_read_are_why_no_tests_run() {
    let why = "The folder of shop/pay is missing.";
    let facts = RepoFacts {
        commands: Err(why.into()),
        ..facts()
    };
    let mut ui = list_of(&[page_of(&facts, None)]);
    assert_eq!(ui.keys("r"), []);
    assert_shows(&ui, &[why]);
}

#[test]
fn the_page_says_that_the_tests_run() {
    let mut page = after(last_run(None, PASSED), true);
    page.runs.now = Some(RunsNow {
        repo: REPO.into(),
        since: ago(3),
    });
    let ui = open_page(page);
    assert!(row(&ui, POINT).contains("Tests run"), "{}", ui.text());
}

/// Each question starts the sandbox, beside tests that need the computer.
#[test]
fn only_the_repo_that_is_tested_is_asked_for_often() {
    let page = |name: &str| RepoPage {
        repo: name.into(),
        runs: RepoRuns {
            now: Some(RunsNow {
                repo: "A/One".into(),
                since: ago(3),
            }),
            ..RepoRuns::default()
        },
        ..page_of(&facts(), None)
    };
    let pages = ["a/one", "a/two", "a/three"].map(page);
    let mut ui = list_of(&pages);
    let mut asked = Vec::new();
    for second in 1..=58 {
        let time = now() + SignedDuration::from_secs(second);
        asked.extend(tell(&mut ui, &pages, time));
    }
    assert!(asked.len() > 8, "{asked:?}");
    assert!(asked.iter().all(|name| name == "a/one"), "{asked:?}");
    let time = now() + SignedDuration::from_secs(62);
    let asked = tell(&mut ui, &pages, time);
    assert!(asked.contains(&"a/two".into()), "{asked:?}");
}

/// Tests often fail for what the setup didn't get.
#[test]
fn the_page_names_what_the_setup_did_not_get() {
    let mut last = last_run(PASSED, FAILED);
    let blocked = |name: &str| format!("{name} isn't on the list of allowed hosts");
    let setup = last.setup.as_mut().expect("a setup");
    setup.seen.blocked = vec![blocked("npm.example.com"), blocked("both.example.com")];
    let tests = last.tests.as_mut().expect("tests");
    tests.seen.blocked = vec![blocked("both.example.com"), blocked("db.example.com")];
    let mut ui = open_page(after(last, false));
    ui.size = (120, 45);
    let text = ui.text();
    for name in ["npm", "both", "db"] {
        let name = format!("{name}.example.com");
        assert_eq!(text.matches(&name).count(), 1, "{text}");
    }
}

#[test]
fn the_page_says_if_nothing_limited_the_memory() {
    const TEXT: &str = "Nothing limited its memory.";
    for of_setup in [true, false] {
        let mut last = last_run(PASSED, PASSED);
        let part = if of_setup {
            &mut last.setup
        } else {
            &mut last.tests
        };
        part.as_mut().expect("it ran").seen.is_memory_open = true;
        assert_shows(&open_page(after(last, false)), &[TEXT]);
    }
    assert!(!open_page(after(last_run(PASSED, PASSED), false)).shows(TEXT));
}

/// The output is whole, or the page says that there is more.
#[test]
fn output_that_is_cut_says_so() {
    let mut last = last_run(PASSED, FAILED);
    let lines: Vec<_> = (1..=9).map(|line| format!("line {line} of 9")).collect();
    last.tests.as_mut().expect("tests").seen.output = lines.join("\n");
    let mut ui = open_page(after(last, false));
    let (mut is_whole, mut is_cut, mut is_out) = (false, false, false);
    for height in 24..45 {
        ui.size = (80, height);
        let shown = lines.iter().filter(|line| ui.shows(line)).count();
        assert_eq!(ui.shows(MORE), shown < 9, "{height}\n{}", ui.text());
        // The end is what counts.
        assert_eq!(ui.shows("line 9 of 9"), shown > 0, "{}", ui.text());
        is_whole |= shown == 9;
        is_cut |= (1..9).contains(&shown);
        is_out |= shown == 0;
    }
    assert!(is_whole && is_cut, "{is_whole} {is_cut} {is_out}");
}

/// Two long reasons above the page, and a point whose texts need several rows.
#[test]
fn a_long_reason_leaves_room_for_the_page() {
    let facts = RepoFacts {
        sandbox: Err("bwrap is missing.".into()),
        main_run: Ok(Some(last_run(None, FAILED).in_short(false))),
        ..facts()
    };
    let mut ui = open_page(page_of(&facts, Some(last_run(None, FAILED))));
    fails(&mut ui, 2, &"The settings are wrong. ".repeat(60));
    assert_shows(&ui, &["The settings are wrong.", POINT, "Why", MORE]);
}

#[test]
fn a_setup_that_failed_shows_what_it_wrote() {
    let mut last = last_run(FAILED, None);
    let setup = last.setup.as_mut().expect("a setup");
    setup.seen.blocked = vec!["npm.example.com isn't on the list of allowed hosts".into()];
    let mut ui = open_page(after(last, false));
    ui.size = (120, 45);
    assert_shows(&ui, &["npm.example.com isn't", "the setup wrote this"]);
    assert_eq!(ui.keys("y"), [Effect::Copy("the setup wrote this".into())]);
}

#[test]
fn an_empty_output_replaces_nothing_that_was_copied() {
    let mut last = last_run(None, PASSED);
    last.tests.as_mut().expect("tests").seen.output = " \n".into();
    let mut ui = open_page(after(last, false));
    assert!(!ui.hints().contains("Copy"), "{}", ui.hints());
    assert_eq!(ui.keys("y"), []);
    assert_shows(&ui, &["There is nothing to copy here."]);
}

#[test]
fn github_is_asked_again_from_the_list_and_from_the_page() {
    for opens in [false, true] {
        let mut ui = list_of(&[after(last_run(None, PASSED), false)]);
        ui.size = (160, 45);
        if opens {
            ui.key(ENTER);
        }
        assert_shows(&ui, &["R Check again"]);
        assert_eq!(asked_of(&ui.keys("R")), RepoRequest::LookAgain(REPO.into()));
    }
}

/// How it was before says nothing about now.
#[test]
fn an_old_page_does_not_say_how_a_repo_is() {
    let mut ui = list_of(&[after(last_run(None, PASSED), false)]);
    fails(&mut ui, 5, "Line 3 of your settings is wrong.");
    assert_shows(&ui, &["Not checked", "Line 3 of your settings is wrong."]);
    assert!(!ui.shows("Ready"), "{}", ui.text());
    ui.key(ENTER);
    assert_shows(&ui, &["This is from", "Line 3 of your settings", "Sandbox"]);
}

/// Nobody would hear of it. The key of a run starts the engine again then.
#[test]
fn nothing_is_sent_while_the_engine_is_away() {
    let mut page = after(last_run(None, PASSED), false);
    page.runs.now = Some(RunsNow {
        repo: REPO.into(),
        since: ago(3),
    });
    let mut ui = list_of(&[page]);
    ui.app.on_disconnect();
    assert_eq!(ui.keys("x"), []);
    ui.app.on_message(same_version());
    assert_eq!(asked_of(&ui.keys("x")), RepoRequest::StopTests(REPO.into()));
}

/// Its page is open while the list arrives without it.
#[test]
fn the_open_page_of_a_repo_that_left_the_settings_still_works() {
    let mut ui = list_of(&[after(last_run(None, PASSED), false)]);
    let later = now() + SignedDuration::from_secs(21);
    let (ask, at) = ui.looks_for(later).expect("a question");
    assert_eq!(at, Subject::Repos);
    ui.key(ENTER);
    let answer = Ok(Box::new(Content::Repos(vec!["shop/web".into()])));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert_shows(&ui, &["r Run the tests"]);
    assert_eq!(asked_of(&ui.keys("r")), RepoRequest::RunTests(REPO.into()));
}

/// The repos of the demo are made up, and so are their addresses.
#[test]
fn the_demo_opens_no_page() {
    let mut ui = Ui::demo();
    ui.command(":repos");
    ui.read();
    assert_eq!(ui.keys("o"), []);
    assert_shows(&ui, &["The repos of the demo have no page."]);
}
