use super::*;
use crate::domain::SplitFile;

fn part(title: &str, files: &[usize], criteria: &[usize]) -> ProposedPart {
    ProposedPart {
        title: title.into(),
        words: format!("Why {title}."),
        files: files.into(),
        criteria: criteria.into(),
    }
}

/// Five files, of which the last is in no part, and `b.rs` in two.
fn split() -> ProposedSplit {
    let file = |path: &str| SplitFile {
        path: path.into(),
        lines: 10,
    };
    ProposedSplit {
        why: "The form can go first.".into(),
        parts: vec![
            part("Form", &[0, 1], &[0]),
            part("Card", &[1, 2], &[0, 1]),
            part("Cash", &[3], &[]),
        ],
        files: ["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"].map(file).into(),
        generated: Vec::new(),
        criteria: vec!["Visa works".into(), "Cash works".into()],
        made_up: 0,
        gaps: Vec::new(),
        by_ai: None,
    }
}

fn files(split: &ProposedSplit) -> Vec<&[usize]> {
    split.parts.iter().map(|part| &part.files[..]).collect()
}

fn titles(split: &ProposedSplit) -> Vec<&str> {
    split.parts.iter().map(|part| &part.title[..]).collect()
}

#[test]
fn a_part_gets_another_title_but_no_empty_one() {
    let mut split = split();

    assert!(split.rename(1, "  Take cards "));

    assert_eq!(titles(&split), ["Form", "Take cards", "Cash"]);
    let long = "ä".repeat(TITLE_OF_PART + 1);
    for title in ["", "   ", "Two\nrows", &long] {
        assert!(!split.rename(1, title), "{title:?}");
    }
    assert!(split.rename(1, &long[..TITLE_OF_PART * 2]));
    assert!(!split.rename(3, "Nobody"));
}

/// Everything stays in one of the parts, and nothing is there twice.
#[test]
fn two_parts_become_one_with_all_that_both_have() {
    let mut split = split();

    assert!(split.join(0));

    let expected = ProposedPart {
        words: "Why Form.\n\nWhy Card.".into(),
        ..part("Form", &[0, 1, 2], &[0, 1])
    };
    assert_eq!(split.parts, [expected, part("Cash", &[3], &[])]);
}

#[test]
fn the_last_part_has_no_next_one() {
    let mut split = split();
    assert!(!split.join(2));
    assert_eq!(split.parts.len(), 3);
}

#[test]
fn at_least_two_parts_stay() {
    let mut split = split();
    assert!(split.drop_part(2));

    assert!(!split.drop_part(0));
    assert!(!split.join(0));

    assert_eq!(titles(&split), ["Form", "Card"]);
}

#[test]
fn what_only_a_dropped_part_had_is_in_none() {
    let mut split = split();

    assert!(split.drop_part(1));

    let left: Vec<_> = split.files_left().iter().map(|file| &file.path).collect();
    assert_eq!(left, ["c.rs", "e.rs"]);
    assert!(!split.drop_part(2), "there are only two");
}

#[test]
fn a_part_moves_up_and_down_as_far_as_there_are_others() {
    let mut split = split();

    assert_eq!(split.move_part(0, Toward::End), Some(1));
    assert_eq!(titles(&split), ["Card", "Form", "Cash"]);
    assert_eq!(split.move_part(2, Toward::Start), Some(1));
    assert_eq!(titles(&split), ["Card", "Cash", "Form"]);
    for (part, toward) in [(0, Toward::Start), (2, Toward::End), (3, Toward::End)] {
        assert_eq!(split.move_part(part, toward), None);
    }
    assert_eq!(titles(&split), ["Card", "Cash", "Form"]);
}

#[test]
fn a_file_moves_from_one_part_to_another() {
    let mut split = split();

    assert!(split.move_file(0, Some(0), Some(2)));

    assert_eq!(files(&split), [&[1][..], &[1, 2], &[3, 0]]);
}

/// It would be there twice otherwise.
#[test]
fn a_shared_file_goes_to_a_part_that_has_it_already() {
    let mut split = split();

    assert!(split.move_file(1, Some(0), Some(1)));

    assert_eq!(files(&split), [&[0][..], &[1, 2], &[3]]);
}

#[test]
fn a_file_can_leave_all_parts_and_come_back() {
    let mut split = split();

    assert!(split.move_file(3, Some(2), None));
    assert_eq!(split.files_left().len(), 2);
    assert!(split.move_file(4, None, Some(0)));

    assert_eq!(files(&split), [&[0, 1, 4][..], &[1, 2], &[]]);
}

#[test]
fn a_file_moves_only_from_where_it_is() {
    let mut split = split();
    let before = split.clone();
    let impossible = [
        (0, Some(1), Some(2)),
        (0, None, Some(2)),
        (9, None, Some(0)),
        (0, Some(0), Some(3)),
        (0, Some(3), Some(0)),
        (0, Some(0), Some(0)),
        (4, None, None),
    ];
    for (file, from, to) in impossible {
        assert!(!split.move_file(file, from, to), "{file} {from:?} {to:?}");
    }
    assert_eq!(split, before);
}

/// What the AI has said stays, whatever the user does, so that they can go back.
#[test]
fn the_parts_of_the_ai_are_kept_beside_those_of_the_user() {
    let mut split = split();
    let by_ai = split.parts.clone();
    let mut first = split.clone();
    first.join(0);
    let mut second = first.clone();
    second.rename(0, "Both");

    assert_eq!(split.keep(&by_ai, first.parts.clone()), Ok(()));
    assert_eq!(split.keep(&first.parts, second.parts.clone()), Ok(()));

    assert_eq!(split.parts, second.parts);
    assert_eq!(split.by_ai.as_ref(), Some(&by_ai));
    assert_eq!(split.proposed(), by_ai);
    assert_eq!(split.keep(&second.parts, by_ai.clone()), Ok(()));
    assert_eq!((split.by_ai, split.parts), (None, by_ai));
}

#[test]
fn parts_that_somebody_changed_meanwhile_stay() {
    let mut split = split();
    let before = split.clone();
    let mut other = split.clone();
    other.join(0);

    let kept = split.keep(&other.parts, other.parts.clone());

    assert_eq!((kept, split), (Err(NotKept::Others), before));
}

#[test]
fn parts_that_can_not_be_are_refused() {
    let good = || part("Good", &[0], &[0]);
    let impossible = [
        vec![],
        vec![good()],
        vec![good(), part("", &[1], &[])],
        vec![good(), part("Strange file", &[5], &[])],
        vec![good(), part("Twice", &[2, 1, 2], &[])],
        vec![good(), part("Strange criterion", &[1], &[2])],
        vec![good(), part("Without a file", &[], &[1])],
        vec![part("Nothing", &[], &[]), part("At all", &[], &[])],
    ];
    for parts in impossible {
        let mut split = split();
        let before = split.clone();
        let seen = split.parts.clone();
        let kept = split.keep(&seen, parts.clone());
        assert_eq!(
            (kept, split),
            (Err(NotKept::Impossible), before),
            "{parts:?}"
        );
    }
}

/// The AI can name files that aren't there. The user can still go back to its parts.
#[test]
fn the_parts_of_the_ai_can_come_back_also_without_a_file() {
    let mut split = split();
    split.parts = vec![part("Form", &[0], &[]), part("Card", &[], &[])];
    let by_ai = split.parts.clone();
    let mut changed = by_ai.clone();
    changed[1].files.push(1);

    assert_eq!(split.keep(&by_ai, changed.clone()), Ok(()));
    assert_eq!(split.keep(&changed, by_ai.clone()), Ok(()));

    assert_eq!((split.parts, split.by_ai), (by_ai, None));
}

#[test]
fn it_is_known_who_left_a_part_without_a_file() {
    let mut split = split();
    split.parts.push(part("Docs", &[], &[]));
    assert!(!split.is_emptied(3), "the AI");
    let by_ai = split.parts.clone();
    split.move_file(3, Some(2), None);
    split.rename(3, "Words");
    split.by_ai = Some(by_ai);

    let emptied: Vec<bool> = (0..5).map(|part| split.is_emptied(part)).collect();
    assert_eq!(emptied, [false, false, true, false, false]);
}
