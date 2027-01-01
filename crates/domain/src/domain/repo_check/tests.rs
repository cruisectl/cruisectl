use super::RepoPointState::{Fine, Gap, Hint, NotRead, NotRun, Old};
use super::*;
use crate::domain::work::{OutOfMemory, SeenTests};

const ALL: [RepoNeed; 7] = [
    RepoNeed::Sandbox,
    RepoNeed::Guide,
    RepoNeed::Setup,
    RepoNeed::Tests,
    RepoNeed::MainRun,
    RepoNeed::RequiredChecks,
    RepoNeed::Protection,
];

const NO_SETUP: Result<RepoCommands, String> = Ok(RepoCommands {
    has_setup: false,
    has_test: true,
});
const NO_TEST: Result<RepoCommands, String> = Ok(RepoCommands {
    has_setup: true,
    has_test: false,
});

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
        ..RepoGuides::default()
    }
}

fn too_large(name: &str) -> UnreadGuide {
    UnreadGuide {
        name: name.into(),
        why: "it is too large".into(),
    }
}

/// It lacks nothing.
fn ready() -> RepoFacts {
    RepoFacts {
        sandbox: Ok(()),
        guides: Ok(guides(&["# Guide\n\nRun `npm test`.\n"])),
        commands: Ok(RepoCommands {
            has_setup: true,
            has_test: true,
        }),
        lock_files: Ok(vec!["package-lock.json".into()]),
        rules: Ok(BranchRules {
            branch: "main".into(),
            required: vec!["build".into()],
            others: OtherChecks::No,
            stops_pushes: Some(true),
            stops_overwriting: Some(true),
        }),
        main_run: Ok(Some(run(Some(TestsEnd::Passed), Some(TestsEnd::Passed)))),
    }
}

/// It has nothing, and all of that is known.
fn bare() -> RepoFacts {
    RepoFacts {
        sandbox: Err("Install the package bubblewrap.".into()),
        guides: Ok(RepoGuides::default()),
        commands: Ok(RepoCommands {
            has_setup: false,
            has_test: false,
        }),
        lock_files: Ok(vec!["package-lock.json".into()]),
        rules: Ok(BranchRules {
            branch: "main".into(),
            required: Vec::new(),
            others: OtherChecks::No,
            stops_pushes: Some(false),
            stops_overwriting: Some(false),
        }),
        main_run: Ok(None),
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
fn only_a_missing_sandbox_stops_agents() {
    let mut facts = bare();
    assert!(stops_agents(&check(&facts)));
    facts.sandbox = Ok(());
    assert!(!stops_agents(&check(&facts)));
    let broken = with(|facts| facts.sandbox = Err("No sandbox.".into()));
    assert!(stops_agents(&check(&broken)));
}

#[test]
fn unattended_work_stops_if_nobody_looked_for_a_sandbox() {
    assert!(stops_agents(&[]));
    let mut points = check(&ready());
    points.retain(|point| point.what != RepoNeed::Sandbox);
    assert!(stops_agents(&points));
}

#[test]
fn a_missing_sandbox_says_what_to_do_and_what_went_wrong() {
    let help = |words: &str| {
        let facts = with(|facts| facts.sandbox = Err(words.into()));
        assert_eq!(state(&facts, RepoNeed::Sandbox), Gap);
        help(&facts, RepoNeed::Sandbox)
    };
    assert_eq!(
        help("bwrap: setting up uid map: \u{1b}[2J\u{202e}Permission denied"),
        "On Linux, install or update the package bubblewrap. The sandbox doesn't work here for \
         this reason: bwrap: setting up uid map: [2JPermission denied."
    );
    assert!(help(" ").ends_with("for this reason: Nobody knows why."));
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
        facts.commands = NO_SETUP;
        facts.main_run = Ok(None);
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

/// Such as if the folder of the repo is on a disk that isn't connected.
#[test]
fn unknown_settings_are_no_missing_command() {
    for sandbox in [Ok(()), Err("No sandbox.".to_owned())] {
        let facts = with(|facts| {
            facts.commands = Err("The folder is missing.".into());
            facts.sandbox = sandbox;
        });
        for what in [RepoNeed::Setup, RepoNeed::Tests, RepoNeed::MainRun] {
            let point = point(&facts, what);
            assert_eq!(point.state, NotRead("The folder is missing.".into()));
            assert_eq!((point.help, point.way), (None, None));
        }
    }
}

#[test]
fn a_run_that_cannot_be_read_is_not_missing() {
    let mut facts =
        with(|facts| facts.main_run = Err(UnsureRun::Lost("It is of a newer version.".into())));
    let unread = NotRead("It is of a newer version.".into());
    assert_eq!(state(&facts, RepoNeed::MainRun), unread);
    assert_eq!(state(&facts, RepoNeed::Setup), Fine);
    facts.commands = NO_TEST;
    assert_eq!(state(&facts, RepoNeed::MainRun), NotRun);
}

/// The tests can have passed without one.
#[test]
fn after_a_run_that_cannot_be_read_a_setup_may_not_be_needed() {
    let facts = with(|facts| {
        facts.commands = NO_SETUP;
        facts.main_run = Err(UnsureRun::Lost("It is broken.".into()));
    });
    assert_eq!(state(&facts, RepoNeed::Setup), Hint);
    let help = help(&facts, RepoNeed::Setup);
    assert!(
        help.contains("If its tests don't do that themselves"),
        "{help}"
    );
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
    assert_eq!(point.way, Some(RepoWay::NewFile("AGENTS.md".into())));
    let help = point.help.expect("help");
    // There can be one that has only headings.
    assert!(help.starts_with("Write a short `AGENTS.md`"), "{help}");
    for part in ["build", "test", "format", "touch"] {
        assert!(help.contains(part), "{part}");
    }
}

/// Many repos only have a line in one file that names the other one, or a link to it.
#[test]
fn a_guide_that_only_names_the_other_one_is_a_gap() {
    for texts in [
        &["See @AGENTS.md"][..],
        &["See @AGENTS.md", "# Guide"],
        &["AGENTS.md#commands"],
        &[""],
    ] {
        let facts = with(|facts| facts.guides = Ok(guides(texts)));
        assert_eq!(state(&facts, RepoNeed::Guide), Gap, "{texts:?}");
    }
    let facts = with(|facts| facts.guides = Ok(guides(&["@AGENTS.md", "Run `npm test`."])));
    assert_eq!(state(&facts, RepoNeed::Guide), Fine);
}

#[test]
fn nobody_knows_what_another_file_says() {
    let of = |file: &str| {
        let texts = ["# Guide", &format!("See @{file}")];
        with(|facts| facts.guides = Ok(guides(&texts)))
    };
    let why = "The guide names \"docs/gone.md\" and hardly more. cruisectl can't tell whether \
               that says how to work here, so look yourself.";
    assert_eq!(
        state(&of("docs/gone.md"), RepoNeed::Guide),
        NotRead(why.into())
    );

    let NotRead(why) = state(
        &of(&format!("a\u{202e}/{}", "b".repeat(500))),
        RepoNeed::Guide,
    ) else {
        panic!("nobody has read it");
    };
    assert!(!why.contains('\u{202e}') && why.len() < 250, "{why}");
}

/// No list has all the words, so a sentence with one that we don't know proves nothing.
#[test]
fn a_sentence_that_names_a_guide_is_neither_fine_nor_a_gap() {
    for texts in [
        &["See AGENTS.md for coding guidelines."][..],
        &["See AGENTS.md for coding guidelines.", "# Guide"],
    ] {
        let facts = with(|facts| facts.guides = Ok(guides(texts)));
        let state = state(&facts, RepoNeed::Guide);
        assert!(
            matches!(&state, NotRead(why) if why.contains("AGENTS.md")),
            "{texts:?}: {state:?}"
        );
    }
    let texts = ["See AGENTS.md for coding guidelines.", "Run `npm test`."];
    let facts = with(|facts| facts.guides = Ok(guides(&texts)));
    assert_eq!(state(&facts, RepoNeed::Guide), Fine);
}

#[test]
fn a_guide_that_cannot_be_read_is_not_missing() {
    for text in [
        "@AGENTS.md",
        "See @AGENTS.md",
        "See AGENTS.md for coding guidelines.",
        "",
        "@docs/rules.md",
    ] {
        let facts = with(|facts| {
            facts.guides = Ok(RepoGuides {
                texts: vec![text.into()],
                left_out: vec![too_large("AGENTS.md")],
                ..RepoGuides::default()
            });
        });
        let why = "cruisectl could not read AGENTS.md, since it is too large.";
        assert_eq!(state(&facts, RepoNeed::Guide), NotRead(why.into()));
    }
}

/// The repo has a guide, but most agents don't know of it.
#[test]
fn a_guide_for_gemini_alone_is_a_hint() {
    let with_gemini = |texts: &[&str], gemini: &str| {
        let guides = RepoGuides {
            for_gemini: Some(gemini.into()),
            ..guides(texts)
        };
        with(|facts| facts.guides = Ok(guides))
    };
    for texts in [&[][..], &["# Guide"]] {
        let facts = with_gemini(texts, "Run `npm test`.");
        assert_eq!(state(&facts, RepoNeed::Guide), Hint, "{texts:?}");
        assert!(help(&facts, RepoNeed::Guide).contains("`GEMINI.md`"));
    }
    for empty in ["", "# GEMINI.md", "@AGENTS.md"] {
        let facts = with_gemini(&[], empty);
        assert_eq!(state(&facts, RepoNeed::Guide), Gap, "{empty}");
    }
    // The others are sent there, or have one of their own.
    for text in ["Run `npm test`.", "See @GEMINI.md", "@GEMINI.md"] {
        let facts = with_gemini(&[text], "Run `npm test`.");
        assert_eq!(state(&facts, RepoNeed::Guide), Fine, "{text}");
    }
    let facts = with_gemini(&["See @GEMINI.md"], "# GEMINI.md");
    assert!(matches!(state(&facts, RepoNeed::Guide), NotRead(_)));
    // Nobody has looked at that file.
    for pointing in ["@docs/gone.md", "Read docs/gone.md first."] {
        let facts = with_gemini(&["See @GEMINI.md"], pointing);
        let state = state(&facts, RepoNeed::Guide);
        assert!(
            matches!(&state, NotRead(why) if why.contains("docs/gone.md")),
            "{pointing}: {state:?}"
        );
    }
    let facts = with_gemini(&["See @docs/rules.md"], "Run `npm test`.");
    assert!(matches!(state(&facts, RepoNeed::Guide), NotRead(_)));
}

/// Claude Code writes the first sentence by itself.
#[test]
fn a_guide_that_names_an_unread_one_is_not_fine() {
    let with_unread = |texts: &[&str], unread: &str| {
        let left_out = vec![too_large(unread)];
        let guides = RepoGuides {
            left_out,
            ..guides(texts)
        };
        state(&with(|facts| facts.guides = Ok(guides)), RepoNeed::Guide)
    };
    let not_read = |unread: &str| {
        let why = format!("cruisectl could not read {unread}, since it is too large.");
        NotRead(why)
    };
    for text in [
        "# CLAUDE.md\n\nThis file provides guidance to Claude Code (claude.ai/code) when working \
         with code in this repository.\n\nSee @AGENTS.md",
        "See AGENTS.md.\nIt has all commands.",
        "See AGENTS.md for:\n- Build commands\n- Code style",
    ] {
        assert_eq!(with_unread(&[text], "AGENTS.md"), not_read("AGENTS.md"));
    }
    let rules = "Run `npm test`.\nNever edit CLAUDE.md by hand.";
    assert_eq!(with_unread(&[rules], "CLAUDE.md"), not_read("CLAUDE.md"));
    assert_eq!(with_unread(&[rules], "AGENTS.md"), Fine);
}

#[test]
fn a_repo_without_a_lock_file_may_need_no_setup() {
    let facts = with(|facts| {
        facts.commands = NO_SETUP;
        facts.main_run = Ok(None);
    });
    let point = point(&facts, RepoNeed::Setup);
    assert_eq!(point.state, Gap);
    assert_eq!(
        point.way,
        Some(RepoWay::Setting("setup = \"npm ci\"".into()))
    );
    assert!(point.help.expect("help").contains("package-lock.json"));
    let facts = with(|facts| {
        facts.commands = NO_SETUP;
        facts.main_run = Ok(None);
        facts.lock_files = Ok(Vec::new());
    });
    assert_eq!(state(&facts, RepoNeed::Setup), Hint);
    let help = help(&facts, RepoNeed::Setup);
    assert!(help.contains("no lock file in the top folder"), "{help}");
}

/// The user copies the line as it is.
#[test]
fn only_a_repo_for_npm_gets_a_line_to_copy() {
    let ways = |files: &[&str]| {
        let mut facts = bare();
        facts.lock_files = Ok(files.iter().map(|file| (*file).into()).collect());
        let points = [RepoNeed::Setup, RepoNeed::Tests].map(|what| point(&facts, what));
        let has_npm = points.each_ref().map(|point| {
            let help = point.help.as_deref().unwrap_or_default();
            help.contains("npm ")
        });
        let ways = points.map(|point| point.way);
        assert_eq!(has_npm, ways.each_ref().map(Option::is_some), "{files:?}");
        ways
    };
    let setup = Some(RepoWay::Setting("setup = \"npm ci\"".into()));
    let test = Some(RepoWay::Setting("test = \"npm test\"".into()));
    assert_eq!(ways(&["package-lock.json"]), [setup, test]);
    for files in [
        &[][..],
        &["Cargo.lock"],
        &["package-lock.json", "Cargo.lock"],
    ] {
        assert_eq!(ways(files), [None, None], "{files:?}");
    }
}

/// Such as with `npm ci && npm test` as the command for the tests.
#[test]
fn tests_that_pass_without_a_setup_may_need_none() {
    let mut facts = with(|facts| {
        facts.commands = NO_SETUP;
        facts.main_run = Ok(Some(run(None, Some(TestsEnd::Passed))));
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
        facts.main_run = Ok(Some(old));
        assert_eq!(state(&facts, RepoNeed::Setup), Gap);
    }
}

#[test]
fn without_a_command_nobody_can_run_the_tests() {
    let facts = with(|facts| facts.commands = NO_TEST);
    let tests = point(&facts, RepoNeed::Tests);
    assert_eq!(tests.state, Gap);
    assert_eq!(
        tests.way,
        Some(RepoWay::Setting("test = \"npm test\"".into()))
    );
    // It ran with a command that isn't there any more.
    let run = point(&facts, RepoNeed::MainRun);
    assert_eq!((run.state, run.way), (Old, None));
}

/// What the page of the user says about it, for each end.
#[test]
fn only_a_known_end_counts_as_failed() {
    let part = |is_setup, how| RanPart {
        seconds: 1,
        seen: SeenTests {
            command: None,
            is_setup,
            how,
            output: String::new(),
            failed_at: None,
            blocked: Vec::new(),
            is_memory_open: false,
            at: Timestamp::UNIX_EPOCH,
        },
    };
    let passed = Some(TestsEnd::Passed);
    let signal = Some(TestsEnd::Signal);
    let no_memory = Some(TestsEnd::OutOfMemory(OutOfMemory::Shared));
    let code = Some(TestsEnd::Code(1));
    for (setup, tests, has_failed) in [
        (None, passed, false),
        (passed, signal, false),
        (signal, None, false),
        (passed, no_memory, false),
        (no_memory, None, false),
        (passed, code, true),
        (None, Some(TestsEnd::TimeUp), true),
        (None, Some(TestsEnd::NotRun), true),
        (code, None, true),
        // Then the tests didn't start.
        (passed, None, true),
    ] {
        let run = LastRun {
            commit: Sha("a1b2c3".into()),
            at: Timestamp::UNIX_EPOCH,
            setup: setup.map(|how| part(true, how)),
            tests: tests.map(|how| part(false, how)),
        };
        assert_eq!(run.has_failed(), has_failed, "{setup:?} {tests:?}");
    }
}

#[test]
fn the_tests_can_run_once_there_is_a_sandbox() {
    let mut facts = with(|facts| facts.main_run = Ok(None));
    let run = point(&facts, RepoNeed::MainRun);
    assert_eq!((run.state, run.way), (NotRun, Some(RepoWay::RunTests)));
    facts.sandbox = Err("No sandbox.".into());
    let run = point(&facts, RepoNeed::MainRun);
    assert_eq!((run.state, run.way), (NotRun, None));
    assert!(
        run.help
            .expect("help")
            .starts_with("Get the sandbox to work first.")
    );
}

#[test]
fn without_a_sandbox_the_tests_cannot_run_again() {
    let old = MainRun {
        is_old: true,
        ..run(None, Some(TestsEnd::Passed))
    };
    for (run, expected, words) in [
        (old, Old, "since the last run"),
        (run(None, Some(TestsEnd::Code(1))), Gap, "The tests fail"),
        (
            run(None, Some(TestsEnd::Signal)),
            NotRun,
            "ended from outside",
        ),
        (run(None, Some(TestsEnd::Passed)), Fine, ""),
    ] {
        let facts = with(|facts| {
            facts.sandbox = Err("No sandbox.".into());
            facts.main_run = Ok(Some(run));
        });
        let point = point(&facts, RepoNeed::MainRun);
        assert_eq!((&point.state, point.way), (&expected, None), "{words}");
        let help = point.help.unwrap_or_default();
        assert!(help.contains(words), "{help}");
        assert_eq!(
            help.starts_with("Get the sandbox to work first."),
            expected != Fine
        );
    }
}

#[test]
fn a_run_of_an_older_commit_says_so() {
    let is_old = true;
    let facts = with(|facts| {
        let run = run(Some(TestsEnd::Passed), Some(TestsEnd::Passed));
        facts.main_run = Ok(Some(MainRun { is_old, ..run }));
    });
    let point = point(&facts, RepoNeed::MainRun);
    assert_eq!(point.state, Old);
    assert_eq!(point.way, Some(RepoWay::RunTests));
    let help = point.help.expect("help");
    assert!(help.contains("since the last run"), "{help}");

    // It may be repaired by now.
    let facts = with(|facts| {
        let run = run(None, Some(TestsEnd::Code(1)));
        facts.main_run = Ok(Some(MainRun { is_old, ..run }));
    });
    assert_eq!(state(&facts, RepoNeed::MainRun), Old);
}

#[test]
fn a_run_that_failed_says_what_failed() {
    let passed = Some(TestsEnd::Passed);
    for (setup, tests, expected, words) in [
        (passed, Some(TestsEnd::Code(1)), Gap, "The tests fail"),
        (
            None,
            Some(TestsEnd::Signal),
            NotRun,
            "The tests were ended from outside",
        ),
        (
            passed,
            Some(TestsEnd::TimeUp),
            Gap,
            "The tests took too long",
        ),
        (
            passed,
            Some(TestsEnd::NotRun),
            Gap,
            "The tests didn't start",
        ),
        (
            passed,
            Some(TestsEnd::OutOfMemory(OutOfMemory::Shared)),
            NotRun,
            "The memory ran out while the tests ran",
        ),
        (
            Some(TestsEnd::OutOfMemory(OutOfMemory::Shared)),
            None,
            NotRun,
            "The memory ran out during the setup",
        ),
        (passed, None, Gap, "The tests didn't start"),
        (None, None, Gap, "The tests didn't start"),
        (Some(TestsEnd::Code(1)), None, Gap, "The setup fails"),
        (
            Some(TestsEnd::Signal),
            None,
            NotRun,
            "The setup was ended from outside",
        ),
        (Some(TestsEnd::TimeUp), None, Gap, "The setup took too long"),
        (Some(TestsEnd::NotRun), None, Gap, "The setup didn't start"),
    ] {
        let facts = with(|facts| facts.main_run = Ok(Some(run(setup, tests))));
        let point = point(&facts, RepoNeed::MainRun);
        assert_eq!(
            (point.state, point.way),
            (expected, Some(RepoWay::RunTests))
        );
        let help = point.help.expect("help");
        assert!(help.starts_with(words), "{help}");
    }
}

/// More for one doesn't help if too much ran at once, or if there is no more.
#[test]
fn a_run_without_enough_memory_says_what_helps() {
    let own = |can_grow| OutOfMemory::Own {
        most_mb: 2048,
        can_grow,
    };
    let either = |can_grow| OutOfMemory::OwnOrShared {
        most_mb: 2048,
        can_grow,
    };
    for (full, has_setting) in [
        (own(true), true),
        (own(false), false),
        (OutOfMemory::Shared, false),
        (either(true), true),
        (either(false), false),
    ] {
        let full = Some(TestsEnd::OutOfMemory(full));
        for (setup, tests) in [(full, None), (None, full)] {
            let facts = with(|facts| facts.main_run = Ok(Some(run(setup, tests))));
            let help = help(&facts, RepoNeed::MainRun);
            assert_eq!(help.contains("memory_gb"), has_setting, "{help}");
        }
    }
}

/// `tools` takes folders, and a name of a program there is an error.
#[test]
fn a_missing_program_needs_its_folder_in_the_settings() {
    for (setup, tests) in [
        (Some(TestsEnd::Code(127)), None),
        (None, Some(TestsEnd::Code(127))),
    ] {
        let facts = with(|facts| facts.main_run = Ok(Some(run(setup, tests))));
        let help = help(&facts, RepoNeed::MainRun);
        assert!(help.contains("add its folder to `tools`"), "{help}");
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
        rules.others = OtherChecks::Yes;
    });
    assert_eq!(state(&facts, RepoNeed::RequiredChecks), Fine);
}

#[test]
fn a_rule_that_we_do_not_know_may_wait_for_checks() {
    let mut facts = with(|facts| {
        let rules = facts.rules.as_mut().expect("rules");
        rules.others = OtherChecks::Unknown("a \u{202e}\"kind\"".into());
    });
    assert_eq!(state(&facts, RepoNeed::RequiredChecks), Fine);
    facts.rules.as_mut().expect("rules").required.clear();
    let point = point(&facts, RepoNeed::RequiredChecks);
    assert_eq!(point.way, Some(RepoWay::RulesPage));
    let NotRead(why) = point.state else {
        panic!("nobody knows it");
    };
    let start = "GitHub has a rule for \"main\" that cruisectl doesn't know, \"a 'kind'\".";
    assert!(why.starts_with(start), "{why}");
}

#[test]
fn an_unprotected_branch_is_a_gap() {
    let facts = bare();
    let point = point(&facts, RepoNeed::Protection);
    assert_eq!(point.state, Gap);
    assert_eq!(point.way, Some(RepoWay::RulesPage));
}

#[test]
fn half_a_protection_names_the_missing_half() {
    let (yes, no) = (Some(true), Some(false));
    let push = "People can still push to \"main\" directly.";
    let overwrite = "People can still overwrite \"main\".";
    for (pushes, overwriting, words) in [
        (no, yes, push),
        (no, None, push),
        (yes, no, overwrite),
        (None, no, overwrite),
    ] {
        let facts = protected(pushes, overwriting);
        let point = point(&facts, RepoNeed::Protection);
        assert_eq!((point.state, point.way), (Hint, Some(RepoWay::RulesPage)));
        assert!(point.help.expect("help").starts_with(words));
    }
    for (pushes, overwriting, words) in [
        (None, yes, "can still push to it directly. Look"),
        (yes, None, "can still overwrite it. Look"),
        (
            None,
            None,
            "can still push to it directly or overwrite it. Look",
        ),
    ] {
        let facts = protected(pushes, overwriting);
        let NotRead(why) = state(&facts, RepoNeed::Protection) else {
            panic!("GitHub doesn't say it");
        };
        assert!(why.contains(words), "{why}");
    }
}

fn protected(pushes: Option<bool>, overwriting: Option<bool>) -> RepoFacts {
    with(|facts| {
        let rules = facts.rules.as_mut().expect("rules");
        (rules.stops_pushes, rules.stops_overwriting) = (pushes, overwriting);
    })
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
    facts.sandbox = Err(bad.into());
    facts.lock_files = Ok(vec![bad.into()]);
    facts.rules.as_mut().expect("rules").branch = bad.into();
    let unread = RepoGuides {
        texts: Vec::new(),
        left_out: vec![UnreadGuide {
            name: bad.into(),
            why: bad.into(),
        }],
        ..RepoGuides::default()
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

/// A name of the repo can't pass for words of ours either.
#[test]
fn texts_from_outside_stay_short_and_in_quotes() {
    let mut facts = with(|facts| {
        facts.commands = NO_SETUP;
        facts.main_run = Ok(None);
        facts.lock_files = Ok(vec!["a. \"Nothing to do here.".into(); 5000]);
        facts.guides = Ok(RepoGuides {
            texts: Vec::new(),
            left_out: vec![too_large(&"b".repeat(1000)); 2000],
            ..RepoGuides::default()
        });
    });
    let setup = help(&facts, RepoNeed::Setup);
    let name = "\"a. 'Nothing to do here.\"";
    let start =
        format!("This repo has packages to install, see {name}, {name}, {name}, 4997 more.");
    assert!(setup.starts_with(&start), "{setup}");
    let NotRead(guide) = state(&facts, RepoNeed::Guide) else {
        panic!("nobody has read it");
    };
    assert!(
        guide.len() < 1000 && guide.ends_with("; 1997 more."),
        "{guide}"
    );

    facts.lock_files = Err("c".repeat(1_000_000));
    let long = NotRead(format!("{}…", "c".repeat(LONGEST_REASON)));
    assert_eq!(state(&facts, RepoNeed::Setup), long);
    facts.lock_files = Err(String::new());
    let unknown = NotRead("Nobody knows why.".into());
    assert_eq!(state(&facts, RepoNeed::Setup), unknown);
}

#[test]
fn the_story_names_the_repo_and_the_criteria() {
    let story = GuideStory::of("shop/\u{1b}web");
    assert_eq!(story.title, "Write a short guide for agents in shop/web");
    let (before, criteria) = story
        .text
        .split_once("## Acceptance criteria")
        .expect("criteria");
    // Nobody has looked for a guide under another name.
    let known = "`shop/web` has no `AGENTS.md` or `CLAUDE.md` in its top folder that says";
    assert!(before.contains(known), "{before}");
    for word in [
        "fewer than 60 lines",
        "Each command in it was run.",
        "No rule is made up",
        "`CLAUDE.md` of the repo already says is kept",
        "`GEMINI.md`, `.github/copilot-instructions.md` or those of an editor",
    ] {
        assert!(criteria.contains(word), "{word} in {criteria}");
    }
}

#[test]
fn only_the_title_of_its_guide_is_about_a_repo() {
    let is_for = |title: &str| GuideStory::is_title_for(title, "shop/web");
    for title in [
        "Write a short guide for agents in shop/web",
        "[Web] Write a short guide for agents in shop/web",
        "docs:Write a short guide for agents in Shop/Web ",
    ] {
        assert!(is_for(title), "{title}");
    }
    for title in [
        "",
        "shop/web",
        "Fix shop/web",
        "Move it from shop/api to shop/web",
        "Write a short guide for agents in shop/web-api",
        "Write a short guide for agents in my-shop/web",
        "Write a short guide for agents in shop/api and shop/web",
        "Rewrite a short guide for agents in shop/web",
        "Write a short guide for agents in shop/web: the commands",
        "\u{e9}\u{e9}\u{e9}rite a short guide for agents in shop/web",
    ] {
        assert!(!is_for(title), "{title}");
    }
}
