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
    proven(proofs, criteria, &|text| {
        text.replace("Hunter22", "[hidden]")
    })
    .expect("a text")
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

A test that passed can still test the wrong thing.
";
    assert_eq!(told.text, expected);
    assert_eq!(told.missing, 2);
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
            "no proof. The commit doesn't have the test `takes_visa` in `tests/pay.rs`.",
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
* Criterion 2: no proof. The commit doesn't have the test that the reviewing agent names.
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
    assert!(proven(&[], criteria, &|text| text.into()).is_none());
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
        let told = proven(&proofs, criteria, &|text| text.into()).expect("a text");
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
