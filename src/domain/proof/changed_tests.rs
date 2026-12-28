//! From the files of a commit to its added lines.

use std::time::Duration;

use super::changed::{added_lines, change, lines_changed};
use super::*;
use crate::domain::ChangeBody;
use crate::domain::weakened::{FilePair, Text};

fn whole(text: &str) -> Text {
    Text::Whole(text.into())
}

fn file(was: Option<Text>, now: Option<Text>) -> FilePair {
    FilePair {
        path: "src/pay.rs".into(),
        old_path: None,
        was,
        now,
    }
}

/// How a proof with this line ends.
fn prove(file: FilePair, line: u32) -> ProofState {
    let head = Sha("a1b2c3".into());
    let proposal = Proposal {
        criterion: CriterionId::of("Visa works"),
        commit: head.clone(),
        answer: Answer::Met,
        target: Some(Target::Change {
            path: "src/pay.rs".into(),
            line,
        }),
        dispute: None,
    };
    let facts = ProofFacts {
        criteria: vec![proposal.criterion.clone()],
        tests: None,
        runs: Vec::new(),
        has_all_runs: false,
        has_unread_failure: false,
        changes: Some(added_lines(&head, &[file], &["src/pay.rs"])),
        checks: None,
        head,
    };
    verify(&proposal, &facts)
}

#[test]
fn only_a_line_that_is_new_proves_something() {
    let change = || file(Some(whole("a\nb\nc\n")), Some(whole("a\nnew\n\nb\nother")));
    let holds = ProofState::Holds {
        where_seen: Seen::Change,
    };
    let not_there = ProofState::Missing(Why::NotThere);
    let lines = [
        (1, &not_there),
        (2, &holds),
        // It is empty.
        (3, &not_there),
        (4, &not_there),
        (5, &holds),
        (6, &not_there),
        (0, &not_there),
    ];
    for (line, state) in lines {
        assert_eq!(prove(change(), line), *state, "line {line}");
    }
    assert_eq!(prove(file(None, Some(whole("a\n"))), 1), holds);
    assert_eq!(prove(file(Some(whole("a\n")), None), 1), not_there);
}

#[test]
fn a_file_without_lines_that_we_know_proves_nothing() {
    let not_read = ProofState::Missing(Why::NotRead);
    let large = || Some(Text::TooLarge("a1".into()));
    let link = Some(Text::Link("../a".into()));
    assert_eq!(prove(file(Some(whole("a")), large()), 1), not_read);
    assert_eq!(prove(file(large(), Some(whole("a"))), 1), not_read);
    assert_eq!(prove(file(None, link), 1), not_read);
    let other = Some(Text::NotText("a1".into()));
    assert_eq!(
        prove(file(None, other), 1),
        ProofState::Missing(Why::NotThere)
    );
}

/// In a hurry, lines look new that aren't.
#[test]
fn a_comparison_without_enough_time_proves_nothing() {
    let change = change(
        &file(Some(whole("a\nb\n")), Some(whole("b\na\n"))),
        Duration::ZERO,
    );
    assert_eq!(change.body, ChangeBody::TooLarge);
}

/// A line that only looks new would be a false proof.
#[test]
fn as_few_lines_as_possible_are_new() {
    let numbered = |number: fn(usize) -> usize| -> String {
        let all = (0..600).map(|at| format!("{}\n", number(at) % 31));
        all.collect()
    };
    let was = numbered(|at| at * at);
    let now = numbered(|at| at * at / 9);

    let change = change(
        &file(Some(whole(&was)), Some(whole(&now))),
        Duration::from_secs(60),
    );

    // At most 239 can be the same, found by trying all.
    assert_eq!((change.added, change.removed), (361, 361));
}

#[test]
fn changed_lines_are_counted_only_if_all_can_be_read() {
    let count = |was, now| lines_changed(&file(was, now));
    let (was, now) = (whole("a\nb\n"), whole("a\nc\nd\n"));
    assert_eq!(count(Some(was), Some(now)), Some(3));
    assert_eq!(count(None, Some(whole("a\n"))), Some(1));
    assert_eq!(count(Some(whole("a\n")), None), Some(1));
    for other in [
        Text::NotText("a1".into()),
        Text::TooLarge("a1".into()),
        Text::Link("b".into()),
        Text::Submodule("a1".into()),
    ] {
        let (was, now) = (Some(other.clone()), Some(whole("a\n")));
        assert_eq!(count(was.clone(), now.clone()), None, "{other:?}");
        assert_eq!(count(now, was), None, "{other:?}");
    }
}
