use uuid::Uuid;

use super::super::outside::Tested;
use super::super::test_run;
use super::*;
use crate::agent::TestStop;
use crate::domain::fixtures::{at, key, pr};
use crate::domain::proof::{HeadTest, Nested, Unread};
use crate::domain::review::{About, Said, Weight};
use crate::domain::work::FindingId;
use crate::domain::{Cleanliness, Gap, Need};

fn sha(name: &str) -> Sha {
    Sha(name.into())
}

fn work(head: Option<&str>, pushed: Option<&str>) -> Work {
    let id = WorkId(Uuid::nil());
    let branch = "feat/pay-1".into();
    Work {
        head: head.map(sha),
        pushed: pushed.map(sha),
        ..Work::new(id, key("PAY-1"), "shop/pay".into(), branch, at(1))
    }
}

fn on_github(head: &str) -> Pr {
    Pr {
        head: sha(head),
        clean: Cleanliness::Unknown(vec![Gap::MergeStatePending]),
        ..pr(1)
    }
}

#[test]
fn a_commit_that_is_none_of_ours_is_only_on_github() {
    let shown = |work: &Work, pr: Option<&str>| {
        let pr = pr.map(on_github);
        let (ours, theirs) = heads(work, pr.as_ref());
        (ours.cloned(), theirs.cloned())
    };
    let ours = work(Some("two"), Some("one"));
    for (pr, theirs) in [
        (None, None),
        // GitHub doesn't have our newest one yet.
        (Some("one"), None),
        (Some("two"), None),
        (Some("three"), Some("three")),
        // Nobody has read which one it is.
        (Some(""), None),
    ] {
        let expected = (Some(sha("two")), theirs.map(sha));
        assert_eq!(shown(&ours, pr), expected, "{pr:?}");
    }
    assert_eq!(shown(&work(None, Some("one")), None).0, Some(sha("one")));
    assert_eq!(shown(&work(None, None), None), (None, None));
}

/// Green checks of the commit before say nothing about this one.
#[test]
fn only_all_checks_of_the_same_commit_count() {
    let known = |head: &str, pr: &Pr| checks(Some(&sha(head)), Some(pr)).is_some();
    assert!(known("one", &on_github("one")));
    assert!(!known("two", &on_github("one")));
    let hidden = Pr {
        clean: Cleanliness::Unknown(vec![Gap::ChecksNotReadable]),
        ..on_github("one")
    };
    assert!(!known("one", &hidden));
    assert!(checks(Some(&sha("one")), None).is_none());
}

#[test]
fn a_dispute_is_settled_only_if_nobody_has_to_do_anything() {
    let said = |text: &str| Said::of(text).expect("words");
    let dispute = |state: FindingState, decision: Option<Decision>| {
        settlement(&AiFinding {
            id: FindingId("1".into()),
            about: About::Code,
            criterion: None,
            place: None,
            words: said("It forgets yen"),
            weight: Weight::High,
            state,
            decision,
            seen: sha("one"),
            more: None,
        })
    };
    let rejected = |reply| FindingState::Rejected {
        reason: said("Nobody has yen"),
        reply,
    };
    let gone = |fixed: Option<&str>| FindingState::Gone {
        fixed: fixed.map(sha),
    };
    let fixed = || FindingState::Fixed(sha("0123456789"));
    let leaves = || Some(Decision::Rejects(said("Not in this story")));
    let writer = Some("Nobody has yen");
    let user = Some("Not in this story");
    for (state, decision, is_settled, how, reason) in [
        (FindingState::Open, None, false, "still open", None),
        (
            fixed(),
            None,
            false,
            "0123456 fixes it. Nobody has checked",
            None,
        ),
        (
            rejected(Reply::NotYet),
            None,
            false,
            "hasn't answered yet.",
            writer,
        ),
        (rejected(Reply::No), None, false, "still sees it.", writer),
        (
            rejected(Reply::Agrees),
            None,
            true,
            "the reviewing one agrees.",
            writer,
        ),
        (
            gone(Some("0123456789")),
            None,
            true,
            "Fixed in 0123456. The",
            None,
        ),
        (
            gone(None),
            None,
            true,
            "The reviewing agent doesn't see it",
            None,
        ),
        (FindingState::Open, leaves(), true, "You rejected it.", user),
        (
            rejected(Reply::No),
            leaves(),
            true,
            "You rejected it.",
            user,
        ),
        // It was right, and the fix is on its way.
        (
            rejected(Reply::Agrees),
            Some(Decision::Wants),
            false,
            "You want it fixed",
            None,
        ),
        (
            fixed(),
            Some(Decision::Wants),
            false,
            "Nobody has checked",
            None,
        ),
        (
            gone(Some("0123456789")),
            Some(Decision::Wants),
            true,
            "Fixed in",
            None,
        ),
    ] {
        let known = dispute(state.clone(), decision);
        assert_eq!(known.is_settled, is_settled, "{state:?}");
        assert!(known.how.contains(how), "{state:?}: {}", known.how);
        assert_eq!(known.reason.as_deref(), reason, "{state:?}");
        assert_eq!(known.words, "It forgets yen");
    }
}

fn about(target: Target) -> Proposal {
    Proposal {
        criterion: CriterionId::of("Visa works"),
        commit: sha("one"),
        answer: Answer::Met,
        target: Some(target),
        dispute: None,
    }
}

fn change_at(line: u32) -> Proposal {
    let path = "src/pay.rs".into();
    about(Target::Change { path, line })
}

/// A page can't hold a file without an end, and the proof has to be in it.
#[test]
fn a_huge_file_is_cut_around_the_proof() {
    let text: String = (1..=50_000).map(|n| format!("line {n}\n")).collect();
    for (line, first, last) in [
        (1, 1, 20_000),
        (30_000, 20_001, 40_000),
        (50_000, 30_001, 50_000),
    ] {
        let file = file(&change_at(line), &text).expect("a file");
        assert_eq!(file.line, Some(line));
        assert_eq!(file.before + 1, first, "{line}");
        assert_eq!(file.lines.first(), Some(&format!("line {first}")));
        assert_eq!(file.lines.last(), Some(&format!("line {last}")));
        assert_eq!(file.after, 50_000 - last, "{line}");
    }
}

#[test]
fn a_line_that_the_file_does_not_have_is_unknown() {
    for line in [0, 3, u32::MAX] {
        let file = file(&change_at(line), "one\ntwo\n").expect("a file");
        assert_eq!((file.line, file.lines.len()), (None, 2), "{line}");
    }
    let gone = Target::Test {
        path: "src/pay.rs".into(),
        name: "pays".into(),
    };
    let file = file(&about(gone), "fn other() {}\n").expect("a file");
    assert_eq!(file.line, None);
}

#[test]
fn the_text_of_a_file_is_safe_to_show() {
    let long = "x".repeat(Row::MOST + 100);
    let text = format!("a\u{1b}[31mb\u{202e}c\n\tfn d()\n{long}\n");
    let file = file(&change_at(1), &text).expect("a file");
    let [first, second, third] = &file.lines[..] else {
        panic!("three lines");
    };
    assert!(!first.contains(['\u{1b}', '\u{202e}']), "{first:?}");
    assert_eq!(second.trim_start(), "fn d()");
    assert!(
        !second.contains('\t') && second.starts_with(' '),
        "{second:?}"
    );
    assert_eq!(third.chars().count(), Row::MOST + 1);
    assert!(third.ends_with('…'));
}

fn no_facts() -> ProofFacts {
    ProofFacts {
        head: sha("one"),
        criteria: Vec::new(),
        tests: None,
        runs: Vec::new(),
        has_all_runs: true,
        has_unread_failure: false,
        changes: None,
        checks: None,
    }
}

/// Whoever reads it can do something about it.
#[test]
fn a_run_of_unittest_without_names_says_what_to_change() {
    let why = |path: &str, has_dots: bool| {
        let problems = Problems {
            runs: vec![NOT_NAMED.into()],
            has_dots,
            ..Problems::default()
        };
        let proposal = about(Target::Test {
            path: path.into(),
            name: "test_visa".into(),
        });
        let proof = Proof {
            criterion: proposal.criterion,
            state: ProofState::Missing(Why::NotSeen),
            target: proposal.target,
            disputes: Vec::new(),
        };
        doubt(&proof, &no_facts(), &problems).expect("a reason")
    };
    assert_eq!(
        why("tests/test_pay.py", true),
        format!("{NOT_NAMED} {ONLY_DOTS}")
    );
    assert_eq!(why("tests/test_pay.py", false), NOT_NAMED);
    assert_eq!(why("src/pay.rs", true), NOT_NAMED);
}

/// Agents name a test with its class, and the file only has its own name.
#[test]
fn a_test_with_its_class_is_the_same_test() {
    const PATH: &str = "tests/test_pay.py";
    const NAMED: &str = "TestPay.test_visa";
    let proof = Proof {
        criterion: CriterionId::of("Visa works"),
        state: ProofState::Missing(Why::NotSeen),
        target: Some(Target::Test {
            path: PATH.into(),
            name: NAMED.into(),
        }),
        disputes: Vec::new(),
    };
    let mut tests = HeadTests {
        commit: sha("one"),
        found: vec![HeadTest {
            path: PATH.into(),
            name: "test_visa".into(),
            line: 6,
            is_skipped: false,
        }],
        unread: Vec::new(),
        confused: Vec::new(),
        nested: vec![Nested {
            path: PATH.into(),
            named: NAMED.into(),
            name: "test_visa".into(),
            line: 6,
        }],
    };
    let facts = |tests: &HeadTests| ProofFacts {
        tests: Some(tests.clone()),
        ..no_facts()
    };
    assert!(lacks_run(&proof, &facts(&tests)));

    tests.unread.push(Unread {
        path: PATH.into(),
        name: "test_visa".into(),
        why: "it is made at run time",
    });
    assert_eq!(
        doubt(&proof, &facts(&tests), &Problems::default()).as_deref(),
        Some("In tests/test_pay.py: it is made at run time.")
    );
}

#[test]
fn our_own_run_tells_whether_unittest_only_wrote_dots() {
    let has_dots = |output: &str, code: i32| {
        let tree = Tree("files".into());
        let run = crate::engine::works::outside::TestRun {
            command: "python3 -m unittest".into(),
            is_setup: false,
            end: crate::agent::TestEnd {
                how: TestStop::Ended,
                code: Some(code),
                output: output.into(),
                tests: Vec::new(),
                is_whole: true,
                is_memory_open: false,
                blocked: Vec::new(),
            },
        };
        let tested = Tested {
            tree: tree.clone(),
            run: Some(run),
        };
        let notes = Loaded {
            items: vec![test_run::note(&tested, at(1))],
            problems: Vec::new(),
        };
        let mut facts = no_facts();
        let known = Known {
            commit: Some(Commit {
                tree,
                changes: Changes {
                    head: facts.head.clone(),
                    files: Vec::new(),
                    is_cut: false,
                },
                tests: HeadTests {
                    commit: facts.head.clone(),
                    found: Vec::new(),
                    unread: Vec::new(),
                    confused: Vec::new(),
                    nested: Vec::new(),
                },
            }),
            ..Known::default()
        };
        let mut problems = Problems::default();
        assert!(known.add_own_run(&mut facts, &notes, &mut problems));
        problems.has_dots
    };
    let sum = "..\nRan 2 tests in 0.003s\n\nOK";
    assert!(has_dots(sum, 0));
    assert!(!has_dots("2 passed in 0.12s", 0));
    // Then the names aren't what is missing.
    assert!(!has_dots(sum, 1));
}

fn passed(name: &str) -> Check {
    Check {
        name: name.into(),
        workflow: None,
        workflow_id: None,
        event: None,
        pr: None,
        app: None,
        run: None,
        attempt: None,
        state: CheckState::Passed,
        need: Need::Unknown,
        job: None,
        url: None,
        at: None,
    }
}

/// Each of these runs has passed.
fn facts(criteria: &[&str], runs: &[&str]) -> ProofFacts {
    let runs = runs.iter().map(|name| passed(name));
    ProofFacts {
        head: sha("one"),
        criteria: criteria.iter().map(|text| CriterionId::of(text)).collect(),
        tests: None,
        runs: Vec::new(),
        has_all_runs: false,
        has_unread_failure: false,
        changes: None,
        checks: Some(HeadChecks {
            commit: sha("one"),
            all: runs.collect(),
        }),
    }
}

fn run(name: &str) -> Target {
    Target::Check { name: name.into() }
}

fn proof(criterion: &str, state: ProofState) -> Proof {
    Proof {
        criterion: CriterionId::of(criterion),
        target: Some(run("Unit tests")),
        state,
        disputes: Vec::new(),
    }
}

/// What the reviewer names there is the place of a fault, or from another commit.
#[test]
fn only_what_could_be_a_proof_is_compared_with_the_planned_check() {
    let facts = facts(&[], &[]);
    let count = |state| shown_by(&proof("Visa works", state), &[], &facts).len();
    for why in [Why::NotMet, Why::Unsure] {
        assert_eq!(count(ProofState::Missing(why)), 0, "{why:?}");
    }
    assert_eq!(count(ProofState::Old), 0);
    for why in [Why::Failed, Why::NotSeen, Why::NotRead, Why::NotThere] {
        assert_eq!(count(ProofState::Missing(why)), 1, "{why:?}");
    }
    let where_seen = crate::domain::proof::Seen::Change;
    assert_eq!(count(ProofState::Holds { where_seen }), 1);
}

/// A story can have a criterion twice, and the reviewer answers for each.
#[test]
fn only_what_shows_the_same_criterion_is_compared_too() {
    let facts = facts(
        &["Visa works", "Amex works"],
        &["Unit tests", "Lint", "Build"],
    );
    let met = |criterion: &str, name: &str| Proposal {
        criterion: CriterionId::of(criterion),
        commit: sha("one"),
        answer: Answer::Met,
        target: Some(run(name)),
        dispute: None,
    };
    let proposals = [
        met("Visa works", "Unit tests"),
        met("Amex works", "Build"),
        met("Visa works", "Made up"),
        met("Visa works", "Lint"),
    ];
    let [shown, _] = <[Proof; 2]>::try_from(proofs(&proposals, &facts)).expect("two");
    assert!(shown.state.holds());
    let compared = shown_by(&shown, &proposals, &facts);
    // The shown one is among the others too.
    assert_eq!(
        compared,
        [&run("Unit tests"), &run("Unit tests"), &run("Lint")]
    );
}
