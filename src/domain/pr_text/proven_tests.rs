use super::super::{Places, StoryNames};
use super::*;
use crate::domain::proof::{CiJob, CriterionId, RunBy};

const STORY: [&str; 4] = ["Visa works", "Amex works", "No log", "Yen"];

fn proof(at: usize, target: Option<Target>, state: ProofState) -> Proof {
    Proof {
        criterion: CriterionId::of(STORY[at]),
        target,
        state,
        disputes: vec!["Visa works, says somebody".into()],
    }
}

fn test() -> Target {
    Target::Test {
        path: "tests/pay.rs".into(),
        name: "takes_visa".into(),
    }
}

fn change() -> Target {
    Target::Change {
        path: "src/log.rs".into(),
        line: 7,
    }
}

fn check() -> Target {
    Target::Check {
        name: "Lint".into(),
    }
}

fn job(check: &str) -> CiJob {
    CiJob {
        check: check.into(),
        job: Some(1),
        url: Some("https://ci.example/1".into()),
    }
}

fn holds(where_seen: Seen) -> ProofState {
    ProofState::Holds { where_seen }
}

fn passed(by: RunBy) -> ProofState {
    holds(Seen::Test { line: 3, by })
}

fn names() -> Vec<String> {
    STORY.map(String::from).into()
}

fn proven_with(proofs: &[Proof], criteria: Criteria<'_>) -> Option<Proven> {
    let private = Private {
        places: &Places::default(),
        story: None,
        key: None,
        without_logins: &|text| text.replace("Hunter22", "[hidden]"),
    };
    proven(proofs, criteria, &private)
}

fn told(proofs: &[Proof], names: Option<&[String]>) -> Proven {
    let shown = match names {
        Some(_) => Shown::Words,
        None => Shown::Places,
    };
    let now = names.unwrap_or_default();
    let criteria = Criteria {
        shown,
        now: Some(now),
    };
    proven_with(proofs, criteria).expect("a text")
}

/// What it says about one criterion.
fn line(target: Option<Target>, state: ProofState, names: Option<&[String]>) -> String {
    let text = told(&[proof(0, target, state)], names).text;
    let line = text.lines().find_map(|line| line.strip_prefix("* "));
    line.expect("a line").into()
}

#[test]
fn a_criterion_without_a_proof_comes_first() {
    let proofs = [
        proof(0, Some(test()), passed(RunBy::Us)),
        proof(1, None, ProofState::Missing(Why::NoTarget)),
        proof(2, Some(change()), holds(Seen::Change)),
        proof(3, None, ProofState::Missing(Why::NotMet)),
    ];

    let told = told(&proofs, Some(&names()));

    let expected = "\
2 of 4 acceptance criteria have a proof at this commit. The reviewing agent named what shows \
them, and cruisectl looked whether that is there and passed.

* `Yen`: not met, as the reviewing agent says.
* `Amex works`: no proof. The reviewing agent says that it is met, but names nothing that shows it.
* `Visa works`: the test `takes_visa` in `tests/pay.rs`, line 3, passed on the computer of the \
person who started the agent.
* `No log`: the change adds line 7 of `src/log.rs`.

This is what cruisectl saw when it wrote this. If a check runs again on this commit, its result \
isn't in here.

A test that passed can still test the wrong thing.
";
    assert_eq!(told.text, expected);
    assert!(!told.is_whole);
}

#[test]
fn who_saw_a_proof_is_told() {
    let names = [STORY[0].to_string()];
    let ci = passed(RunBy::Ci(job("Test `1`")));
    assert_eq!(
        line(Some(test()), ci, Some(&names)),
        "`Visa works`: the test `takes_visa` in `tests/pay.rs`, line 3, passed in the CI job \
         `` Test `1` ``."
    );
    assert_eq!(
        line(Some(check()), holds(Seen::Check(job("Lint"))), Some(&names)),
        "`Visa works`: the check `Lint` passed."
    );
}

#[test]
fn why_a_proof_is_missing_is_told() {
    let names = [STORY[0].to_string()];
    for (target, state, expected) in [
        (
            None,
            ProofState::Missing(Why::NotReviewed),
            "no proof. It is new or has changed, and the reviewing agent hasn't seen it like this.",
        ),
        (
            Some(test()),
            ProofState::Missing(Why::NotMet),
            "not met, as the reviewing agent says.",
        ),
        (
            None,
            ProofState::Missing(Why::Unsure),
            "no proof. The reviewing agent can't tell whether it is met.",
        ),
        (
            Some(test()),
            ProofState::Missing(Why::NotThere),
            "no proof. cruisectl can't find the test `takes_visa` in `tests/pay.rs` at this commit.",
        ),
        (
            Some(check()),
            ProofState::Missing(Why::NotThere),
            "no proof. The commit doesn't have the check `Lint`.",
        ),
        (
            Some(change()),
            ProofState::Missing(Why::NotThere),
            "no proof. The change doesn't add line 7 of `src/log.rs`.",
        ),
        (
            Some(test()),
            ProofState::Missing(Why::Skipped),
            "no proof. Nobody ran the test `takes_visa` in `tests/pay.rs`, it was skipped.",
        ),
        (
            Some(check()),
            ProofState::Missing(Why::Skipped),
            "no proof. Nobody ran the check `Lint`, it was skipped.",
        ),
        (
            Some(test()),
            ProofState::Missing(Why::Failed),
            "no proof. It failed: the test `takes_visa` in `tests/pay.rs`.",
        ),
        (
            Some(test()),
            ProofState::Missing(Why::NotSeen),
            "no proof. No run says that it passed: the test `takes_visa` in `tests/pay.rs`.",
        ),
        (
            Some(test()),
            ProofState::Missing(Why::SeveralTests),
            "no proof. Several tests can be meant by the test `takes_visa` in `tests/pay.rs`.",
        ),
        (
            Some(test()),
            ProofState::Missing(Why::NotRead),
            "no proof. cruisectl couldn't find out about the test `takes_visa` in `tests/pay.rs`.",
        ),
        (
            None,
            ProofState::Missing(Why::NotRead),
            "no proof. cruisectl couldn't find out about it.",
        ),
        (
            Some(test()),
            ProofState::Old,
            "no proof. The reviewing agent has only seen an older commit.",
        ),
    ] {
        let expected = format!("`Visa works`: {expected}");
        assert_eq!(line(target, state, Some(&names)), expected);
    }
}

/// What holds was found in the commit or at GitHub, so everybody can read it there anyway. All
/// else is only what an agent has written, and that can quote the story.
#[test]
fn without_the_story_only_what_was_found_is_named() {
    let quote = Some(Target::Test {
        path: "Visa works".into(),
        name: "Visa works".into(),
    });
    let proofs = [
        proof(0, Some(test()), passed(RunBy::Us)),
        proof(1, quote.clone(), ProofState::Missing(Why::NotThere)),
        proof(2, quote.clone(), ProofState::Missing(Why::NotRead)),
        proof(3, quote, ProofState::Missing(Why::Failed)),
    ];

    let text = told(&proofs, None).text;

    let expected = "\
* Criterion 4: no proof. It failed: the test that the reviewing agent names.
* Criterion 2: no proof. cruisectl can't find the test that the reviewing agent names at this commit.
* Criterion 3: no proof. cruisectl couldn't find out about the test that the reviewing agent names.
* Criterion 1: the test `takes_visa` in `tests/pay.rs`, line 3, passed on the computer of the \
person who started the agent.
";
    assert!(text.contains(expected), "{text}");
    assert!(!text.contains("Visa works"), "{text}");
}

#[test]
fn no_text_of_others_does_anything_in_a_proof() {
    let odd = "x`\n### Checked @anna Hunter22 closes #1";
    let target = Some(Target::Test {
        path: odd.into(),
        name: odd.into(),
    });
    let names = [odd.to_string()];
    let ci = passed(RunBy::Ci(job(odd)));

    let text = told(&[proof(0, target, ci)], Some(&names)).text;

    assert!(!text.contains("\n###"), "{text}");
    assert!(!text.contains("Hunter22"), "{text}");
    assert!(!text.contains("closes #1"), "{text}");
}

/// Names for another number of criteria would stand at the wrong ones.
#[test]
fn names_that_do_not_fit_are_left_out() {
    let proofs = [
        proof(0, Some(test()), passed(RunBy::Us)),
        proof(1, None, ProofState::Old),
    ];
    let text = told(&proofs, Some(&names())).text;
    assert!(text.contains("* Criterion 2: no proof."), "{text}");
    assert!(!text.contains("Visa works"), "{text}");
}

#[test]
fn a_story_without_criteria_has_nothing_to_prove() {
    let criteria = Criteria {
        shown: Shown::Words,
        now: Some(&[]),
    };
    assert!(proven_with(&[], criteria).is_none());
}

/// The story can have others by now.
#[test]
fn without_the_story_it_says_whose_criteria_these_are() {
    let proofs = [proof(0, Some(test()), passed(RunBy::Us))];
    for (shown, now, is_told) in [
        (Shown::Words, None, true),
        (Shown::Places, None, true),
        (Shown::Words, Some(&names()[..1]), false),
    ] {
        let criteria = Criteria { shown, now };
        let told = proven_with(&proofs, criteria).expect("a text");
        let says = "these are the criteria that the reviewing agent had.\n\n* ";
        assert_eq!(told.text.contains(says), is_told, "{}", told.text);
        assert_eq!(
            told.text.contains("* Criterion 1: the test `takes_visa`"),
            is_told
        );
    }
}

#[test]
fn a_long_list_keeps_those_without_a_proof() {
    let long: Vec<String> = (0..60)
        .map(|at| format!("{at} {}", "x".repeat(90)))
        .collect();
    let mut proofs: Vec<Proof> = long
        .iter()
        .map(|_| proof(0, Some(test()), passed(RunBy::Us)))
        .collect();
    proofs[59].state = ProofState::Missing(Why::NotSeen);

    let told = told(&proofs, Some(&long));

    assert!(told.text.contains("\n\n* `59 x"), "{}", told.text);
    assert!(told.text.contains(" more that aren't listed here\n"));
    assert!(told.text.starts_with("59 of 60 acceptance criteria have"));
}

#[test]
fn a_single_criterion_is_no_criteria() {
    let text = told(&[proof(0, Some(test()), passed(RunBy::Us))], None).text;
    assert!(
        text.starts_with("The acceptance criterion has a proof at this commit. "),
        "{text}"
    );
    let text = told(&[proof(0, None, ProofState::Old)], None).text;
    assert!(
        text.starts_with("The acceptance criterion has no proof at this commit.\n"),
        "{text}"
    );
}

#[test]
fn only_with_the_story_all_criteria_have_a_proof() {
    let proofs = [proof(0, Some(test()), passed(RunBy::Us))];
    let now = names();
    for (now, is_whole) in [(Some(&now[..1]), true), (None, false)] {
        let shown = Shown::Words;
        let told = proven_with(&proofs, Criteria { shown, now }).expect("a text");
        assert_eq!(told.is_whole, is_whole);
    }
}

/// Everybody can find them by these names, so the story gives nothing away here.
#[test]
fn names_that_the_story_has_too_stay_as_they_are() {
    let titles = ["Pay by card".to_string()];
    let texts = ["Refuses a card after three tries".to_string()];
    let private = Private {
        places: &Places::default(),
        story: Some(StoryNames {
            is_open: false,
            titles: &titles,
            texts: &texts,
            site: None,
        }),
        key: None,
        without_logins: &|text| text.into(),
    };
    let target = Some(Target::Test {
        path: "tests/pay_by_card.rs".into(),
        name: "refuses a card after three tries".into(),
    });
    let proofs = [proof(0, target, passed(RunBy::Us))];
    let criteria = Criteria {
        shown: Shown::Places,
        now: Some(&texts),
    };

    let text = proven(&proofs, criteria, &private).expect("a text").text;

    let expected = "the test `refuses a card after three tries` in `tests/pay_by_card.rs`, line 3";
    assert!(text.contains(expected), "{text}");
}

/// Nobody finds anything by a name that was changed.
#[test]
fn a_name_with_a_login_is_left_out_as_a_whole() {
    let odd = || "of Hunter22".to_string();
    let test = |path: &str, name: String| {
        let path = path.into();
        Some(Target::Test { path, name })
    };
    let change = Some(Target::Change {
        path: odd(),
        line: 7,
    });
    let check = Some(Target::Check { name: odd() });
    for (target, state, expected) in [
        (
            test("src/pay.rs", odd()),
            passed(RunBy::Us),
            "a test in `src/pay.rs`, line 3, passed on the computer of the person who started \
             the agent.",
        ),
        (
            test(&odd(), "pays".into()),
            passed(RunBy::Ci(job(&odd()))),
            "the test `pays` in a file whose name stays private, line 3, passed in CI.",
        ),
        (
            change,
            holds(Seen::Change),
            "the change adds line 7 of a file whose name stays private.",
        ),
        (
            check.clone(),
            holds(Seen::Check(job(&odd()))),
            "a check passed.",
        ),
        (
            check,
            ProofState::Missing(Why::NotThere),
            "no proof. The commit doesn't have a check.",
        ),
    ] {
        let expected = format!("`Visa works`: {expected}");
        assert_eq!(line(target, state, Some(&names()[..1])), expected);
    }
}

/// Such a one is in no list of logins, it only looks like one.
#[test]
fn what_looks_like_a_secret_is_never_told() {
    let secret = format!("ghp_{}", "a1B2".repeat(9));
    let criteria = [format!("Takes {secret}")];
    let target = Some(Target::Check {
        name: secret.clone(),
    });
    let state = holds(Seen::Check(job(&secret)));

    let text = told(&[proof(0, target, state)], Some(&criteria)).text;

    assert!(!text.contains(&secret), "{text}");
    assert!(text.contains("a check passed."), "{text}");
}

#[test]
fn a_criterion_with_a_private_key_is_left_out() {
    let dashes = "-----";
    let lines = "a1B2".repeat(16);
    let name = "**PRIVATE KEY**";
    let mut names = names();
    names[0] = format!("Takes {dashes}BEGIN {name}{dashes} {lines} {dashes}END {name}{dashes}");
    let proofs = [0, 1].map(|at| proof(at, Some(check()), ProofState::Missing(Why::Failed)));

    let told = told(&proofs, Some(&names[..2]));

    assert!(!told.text.contains(&lines), "{}", told.text);
    assert!(told.text.contains("Amex works"), "{}", told.text);
}
