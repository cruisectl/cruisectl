use super::RepoPointState::{Fine, Gap, Hint, NotRead, NotRun};
use super::*;

const ALL: [RepoNeed; 7] = [
    RepoNeed::Sandbox,
    RepoNeed::Guide,
    RepoNeed::Setup,
    RepoNeed::Tests,
    RepoNeed::MainRun,
    RepoNeed::RequiredChecks,
    RepoNeed::Protection,
];

fn run(setup: Option<TestsEnd>, tests: Option<TestsEnd>) -> MainRun {
    let part = |how| MainRunPart { how, seconds: 42 };
    MainRun {
        commit: Sha("a1b2c3".into()),
        at: Timestamp::UNIX_EPOCH,
        setup: setup.map(part),
        tests: tests.map(part),
        is_old: false,
    }
}

fn guides(texts: &[&str]) -> RepoGuides {
    RepoGuides {
        texts: texts.iter().map(|text| (*text).into()).collect(),
        left_out: Vec::new(),
    }
}

/// It lacks nothing.
fn ready() -> RepoFacts {
    RepoFacts {
        sandbox: Ok(()),
        guides: Ok(guides(&["# Guide\n\nRun `npm test`.\n"])),
        has_setup: true,
        has_tests: true,
        lock_files: Ok(vec!["package-lock.json".into()]),
        rules: Ok(BranchRules {
            branch: "main".into(),
            required: vec!["build".into()],
            has_other_checks: false,
            is_protected: true,
        }),
        main_run: Some(run(Some(TestsEnd::Passed), Some(TestsEnd::Passed))),
    }
}

/// It has nothing, and all of that is known.
fn bare() -> RepoFacts {
    RepoFacts {
        sandbox: Err("Install the package bubblewrap.".into()),
        guides: Ok(RepoGuides::default()),
        has_setup: false,
        has_tests: false,
        lock_files: Ok(vec!["package-lock.json".into()]),
        rules: Ok(BranchRules {
            branch: "main".into(),
            required: Vec::new(),
            has_other_checks: false,
            is_protected: false,
        }),
        main_run: None,
    }
}

fn point(facts: &RepoFacts, what: RepoNeed) -> RepoPoint {
    let mut points = check(facts).into_iter();
    points.find(|point| point.what == what).expect("a point")
}

fn state(facts: &RepoFacts, what: RepoNeed) -> RepoPointState {
    point(facts, what).state
}

fn help(facts: &RepoFacts, what: RepoNeed) -> String {
    point(facts, what).help.expect("help")
}

fn with(change: impl FnOnce(&mut RepoFacts)) -> RepoFacts {
    let mut facts = ready();
    change(&mut facts);
    facts
}

#[test]
fn all_points_are_there_whatever_is_known() {
    for facts in [ready(), bare()] {
        let found: Vec<_> = check(&facts).iter().map(|point| point.what).collect();
        assert_eq!(found, ALL);
    }
}

#[test]
fn a_repo_that_has_all_lacks_nothing() {
    for point in check(&ready()) {
        assert_eq!(point.state, Fine, "{point:?}");
        assert_eq!((point.help, point.way), (None, None));
    }
}

#[test]
fn only_a_missing_sandbox_stops_unattended_work() {
    let mut facts = bare();
    assert!(stops_unattended_work(&check(&facts)));
    facts.sandbox = Ok(());
    assert!(!stops_unattended_work(&check(&facts)));
    let broken = with(|facts| facts.sandbox = Err("No sandbox.".into()));
    assert!(stops_unattended_work(&check(&broken)));
}

#[test]
fn a_missing_sandbox_says_what_to_do() {
    let facts = bare();
    assert_eq!(state(&facts, RepoNeed::Sandbox), Gap);
    let help = help(&facts, RepoNeed::Sandbox);
    assert_eq!(help, "Install the package bubblewrap.");
}

#[test]
fn every_gap_says_why_and_how() {
    for point in check(&bare()) {
        assert!(point.why.ends_with('.'), "{point:?}");
        let help = point.help.as_deref().unwrap_or_default();
        assert!(help.ends_with('.'), "{point:?}");
    }
}

#[test]
fn what_was_not_read_is_no_gap() {
    let facts = with(|facts| {
        facts.guides = Err("Git is away.".into());
        facts.has_setup = false;
        facts.main_run = None;
        facts.lock_files = Err("Git is away.".into());
        facts.rules = Err("GitHub is away.".into());
    });
    let unread = |why: &str| NotRead(why.into());
    assert_eq!(state(&facts, RepoNeed::Guide), unread("Git is away."));
    assert_eq!(state(&facts, RepoNeed::Setup), unread("Git is away."));
    for what in [RepoNeed::RequiredChecks, RepoNeed::Protection] {
        assert_eq!(state(&facts, what), unread("GitHub is away."));
    }
}

#[test]
fn one_guide_is_enough() {
    let facts = with(|facts| facts.guides = Ok(guides(&["", "Run `npm test`."])));
    assert_eq!(state(&facts, RepoNeed::Guide), Fine);
}

#[test]
fn a_missing_guide_says_what_belongs_into_a_short_one() {
    let facts = bare();
    let point = point(&facts, RepoNeed::Guide);
    assert_eq!(point.state, Gap);
    assert_eq!(point.way, Some(RepoWay::NewFile("AGENTS.md")));
    let help = point.help.expect("help");
    for part in ["build", "test", "format", "touch"] {
        assert!(help.contains(part), "{part}");
    }
}

/// Many repos only have a line in one file that names the other one, or a link to it.
#[test]
fn a_guide_that_says_nothing_is_a_gap() {
    for empty in [
        "",
        " \n\n",
        "# Guide\n\n## Commands\n",
        "@AGENTS.md\n",
        "@./CLAUDE.md",
        "AGENTS.md",
        "<!-- Write something here -->\n",
        "<!--\nLater\n-->\n# Guide",
    ] {
        let facts = with(|facts| facts.guides = Ok(guides(&[empty])));
        assert_eq!(state(&facts, RepoNeed::Guide), Gap, "{empty:?}");
    }
    for full in [
        "@docs/rules.md",
        "<!-- a --> Run `npm test`.",
        "Read AGENTS.md",
        "<!-- a\nRun `npm test`.",
    ] {
        let facts = with(|facts| facts.guides = Ok(guides(&[full])));
        assert_eq!(state(&facts, RepoNeed::Guide), Fine, "{full:?}");
    }
}

#[test]
fn a_guide_that_cannot_be_read_is_not_missing() {
    let left_out = vec!["AGENTS.md, since it is too large".to_owned()];
    let facts = with(|facts| {
        facts.guides = Ok(RepoGuides {
            texts: vec!["@AGENTS.md".into()],
            left_out,
        });
    });
    let why = "cruisectl could not read AGENTS.md, since it is too large.";
    assert_eq!(state(&facts, RepoNeed::Guide), NotRead(why.into()));
}

#[test]
fn a_repo_without_a_lock_file_may_need_no_setup() {
    let facts = with(|facts| {
        facts.has_setup = false;
        facts.main_run = None;
    });
    let point = point(&facts, RepoNeed::Setup);
    assert_eq!(point.state, Gap);
    assert_eq!(point.way, Some(RepoWay::Setting("setup = \"npm ci\"")));
    assert!(point.help.expect("help").contains("package-lock.json"));
    let facts = with(|facts| {
        facts.has_setup = false;
        facts.main_run = None;
        facts.lock_files = Ok(Vec::new());
    });
    assert_eq!(state(&facts, RepoNeed::Setup), Hint);
}

/// Such as with `npm ci && npm test` as the command for the tests.
#[test]
fn tests_that_pass_without_a_setup_may_need_none() {
    let mut facts = with(|facts| {
        facts.has_setup = false;
        facts.main_run = Some(run(None, Some(TestsEnd::Passed)));
    });
    assert_eq!(state(&facts, RepoNeed::Setup), Hint);
    facts.lock_files = Err("Git is away.".into());
    assert_eq!(state(&facts, RepoNeed::Setup), Hint);
    facts.lock_files = ready().lock_files;
    for old in [
        run(None, Some(TestsEnd::Code(1))),
        run(Some(TestsEnd::Passed), Some(TestsEnd::Passed)),
        MainRun {
            is_old: true,
            ..run(None, Some(TestsEnd::Passed))
        },
    ] {
        facts.main_run = Some(old);
        assert_eq!(state(&facts, RepoNeed::Setup), Gap);
    }
}

#[test]
fn without_a_command_nobody_can_run_the_tests() {
    let facts = with(|facts| facts.has_tests = false);
    let tests = point(&facts, RepoNeed::Tests);
    assert_eq!(tests.state, Gap);
    assert_eq!(tests.way, Some(RepoWay::Setting("test = \"npm test\"")));
    // An old run says nothing any more.
    let run = point(&facts, RepoNeed::MainRun);
    assert_eq!((run.state, run.way), (NotRun, None));
}

#[test]
fn the_tests_can_run_once_there_is_a_sandbox() {
    let mut facts = with(|facts| facts.main_run = None);
    let run = point(&facts, RepoNeed::MainRun);
    assert_eq!((run.state, run.way), (NotRun, Some(RepoWay::RunTests)));
    facts.sandbox = Err("No sandbox.".into());
    let run = point(&facts, RepoNeed::MainRun);
    assert_eq!((run.state, run.way), (NotRun, None));
}

#[test]
fn a_run_of_an_older_commit_says_so() {
    let is_old = true;
    let facts = with(|facts| {
        let run = run(Some(TestsEnd::Passed), Some(TestsEnd::Passed));
        facts.main_run = Some(MainRun { is_old, ..run });
    });
    let point = point(&facts, RepoNeed::MainRun);
    assert_eq!(point.state, Hint);
    assert_eq!(point.way, Some(RepoWay::RunTests));
    let help = point.help.expect("help");
    assert!(help.contains("since the last run"), "{help}");

    // It may be repaired by now.
    let facts = with(|facts| {
        let run = run(None, Some(TestsEnd::Code(1)));
        facts.main_run = Some(MainRun { is_old, ..run });
    });
    assert_eq!(state(&facts, RepoNeed::MainRun), Hint);
}

#[test]
fn a_run_that_failed_says_what_failed() {
    let after = |setup, tests| with(|facts| facts.main_run = Some(run(setup, tests)));
    let passed = Some(TestsEnd::Passed);
    for (facts, words) in [
        (after(passed, Some(TestsEnd::Code(1))), "The tests fail"),
        (after(None, Some(TestsEnd::Signal)), "The tests fail"),
        (after(passed, Some(TestsEnd::TimeUp)), "`minutes`"),
        (after(passed, Some(TestsEnd::NotRun)), "didn't start"),
        (after(Some(TestsEnd::Code(1)), None), "The setup fails"),
        (after(Some(TestsEnd::TimeUp), None), "`setup_minutes`"),
        (after(Some(TestsEnd::NotRun), None), "didn't start"),
        (after(passed, None), "didn't start"),
        (after(None, None), "didn't start"),
    ] {
        assert_eq!(state(&facts, RepoNeed::MainRun), Gap, "{facts:?}");
        let help = help(&facts, RepoNeed::MainRun);
        assert!(help.contains(words), "{help}");
    }
}

#[test]
fn a_branch_without_required_checks_is_a_gap() {
    let facts = with(|facts| {
        let rules = facts.rules.as_mut().expect("rules");
        rules.required.clear();
        rules.branch = "trunk".into();
    });
    let point = point(&facts, RepoNeed::RequiredChecks);
    assert_eq!(point.state, Gap);
    assert_eq!(point.way, Some(RepoWay::RulesPage));
    assert!(point.help.expect("help").contains("\"trunk\""));
    assert_eq!(state(&facts, RepoNeed::Protection), Fine);
}

#[test]
fn a_workflow_of_another_repo_is_a_required_check_too() {
    let facts = with(|facts| {
        let rules = facts.rules.as_mut().expect("rules");
        rules.required.clear();
        rules.has_other_checks = true;
    });
    assert_eq!(state(&facts, RepoNeed::RequiredChecks), Fine);
}

#[test]
fn an_unprotected_branch_is_a_gap() {
    let facts = bare();
    let point = point(&facts, RepoNeed::Protection);
    assert_eq!(point.state, Gap);
    assert_eq!(point.way, Some(RepoWay::RulesPage));
}

#[test]
fn no_log_has_what_a_guide_says() {
    let shown = format!("{:?}", guides(&["a secret"]));
    assert!(!shown.contains("a secret"), "{shown}");
}

#[test]
fn a_text_of_the_repo_cannot_change_the_screen() {
    let bad = "a\u{1b}[2J\u{202e}b";
    let mut facts = bare();
    facts.lock_files = Ok(vec![bad.into()]);
    facts.rules.as_mut().expect("rules").branch = bad.into();
    let unread = RepoGuides {
        texts: Vec::new(),
        left_out: vec![bad.into()],
    };
    facts.guides = Ok(unread);
    let shown = check(&facts).into_iter().map(|point| {
        let read = match point.state {
            NotRead(why) => why,
            _ => String::new(),
        };
        read + &point.help.unwrap_or_default()
    });
    let shown: String = shown.collect();
    assert!(!shown.contains(['\u{1b}', '\u{202e}']), "{shown:?}");
}
