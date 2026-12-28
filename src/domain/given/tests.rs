use super::*;
use crate::domain::samples::{at, review_draft, sha};

fn note(line: u32, body: &str) -> LineRemark {
    LineRemark {
        id: uuid::Uuid::from_u128(line.into()),
        path: "src/pay.rs".into(),
        line,
        from: None,
        side: Side::New,
        code: "pay();".into(),
        body: body.into(),
        ..review_draft().lines[1].clone()
    }
}

fn draft(lines: &[u32], lost: &[u32]) -> ReviewDraft {
    let notes = |lines: &[u32]| lines.iter().map(|line| note(*line, "Why?")).collect();
    ReviewDraft {
        lines: notes(lines),
        lost: notes(lost),
        ..review_draft()
    }
}

fn lines(notes: &[LineRemark]) -> Vec<u32> {
    notes.iter().map(|note| note.line).collect()
}

fn given(draft: &ReviewDraft) -> Vec<(u32, Option<Sha>, Timestamp)> {
    let all = draft.given.iter();
    all.map(|one| (one.note.line, one.commit.clone(), one.at))
        .collect()
}

fn noted(note: LineRemark) -> Noted {
    Noted {
        note,
        commit: Some(sha()),
        may_not_fit: false,
    }
}

#[test]
fn a_given_note_stays_here_but_not_for_github() {
    let draft = draft(&[1, 2], &[3, 4]);
    let now = draft.with_given(&[note(2, "Why?"), note(3, "Why?")], at(7));
    assert_eq!((lines(&now.lines), lines(&now.lost)), (vec![1], vec![4]));
    assert_eq!(given(&now), [(2, Some(sha()), at(7)), (3, None, at(7))]);
}

#[test]
fn a_note_with_another_text_is_not_the_given_one() {
    let now = draft(&[1], &[]).with_given(&[note(1, "Changed meanwhile")], at(7));
    assert_eq!((lines(&now.lines), given(&now)), (vec![1], vec![]));
}

#[test]
fn a_note_that_is_given_again_is_there_once() {
    let once = draft(&[1, 2], &[]).with_given(&[note(1, "Why?"), note(2, "Why?")], at(7));
    let moved = ReviewDraft {
        head: Sha("another".into()),
        ..once
    };
    let twice = moved.with_given(&[note(1, "Why?")], at(8));
    // Its lines have their numbers in the commit from before.
    let expected = [(2, Some(sha()), at(7)), (1, Some(sha()), at(8))];
    assert_eq!(given(&twice), expected);
}

#[test]
fn only_the_oldest_given_notes_go() {
    let all: Vec<u32> = (1..=u32::try_from(MOST_GIVEN).expect("small") + 2).collect();
    let draft = draft(&all, &[]);
    let notes = draft.lines.clone();
    let now = draft.with_given(&notes, at(7));
    assert_eq!(now.given.len(), MOST_GIVEN);
    assert_eq!(now.given[0].note.line, 3);
}

#[test]
fn a_message_has_the_place_the_code_and_the_words_of_each_note() {
    let first = LineRemark {
        from: Some(10),
        code: "let a = pay();\nlet b = a;".into(),
        ..note(11, "Rename both.\n\nAlso in the tests.")
    };
    let second = Noted {
        note: LineRemark {
            side: Side::Old,
            ..note(20, "Bring it back")
        },
        commit: None,
        may_not_fit: true,
    };
    let text = notes_in_words(&[noted(first), second]);
    let short = sha().short().to_owned();
    let expected = format!(
        "{START}\n\n\
         1. src/pay.rs:10-11, in {short}\n   > let a = pay();\n   > let b = a;\n   \
         Rename both.\n\n   Also in the tests.\n\n\
         2. src/pay.rs:20, lines that are gone (the code has changed)\n   > pay();\n   \
         Bring it back"
    );
    assert_eq!(text, expected);
}

#[test]
fn a_message_has_no_token_and_only_the_start_of_long_code() {
    let token = format!("ghp_{}", "a1B2".repeat(9));
    let code: Vec<String> = (1..=30).map(|line| format!("line {line}")).collect();
    let long = LineRemark {
        code: code.join("\n"),
        ..note(30, &format!("Not {token}"))
    };
    let wide = LineRemark {
        code: format!("{}end", "é".repeat(200)),
        ..note(32, "Why?")
    };
    let secret = LineRemark {
        code: format!("let key = \"{token}\";"),
        ..note(31, "Why?")
    };
    let text = notes_in_words(&[noted(long), noted(secret), noted(wide)]);
    assert!(!text.contains(&token), "{text}");
    assert!(text.contains("   > line 20\n   > ...\n   Not "), "{text}");
    assert!(text.contains("é...\n") && !text.contains("éend"), "{text}");
}

/// Without the lines around it, the same line somewhere else would look like it.
#[test]
fn a_note_that_can_not_be_found_again_says_nothing_about_its_lines() {
    let changes = Changes {
        head: sha(),
        files: Vec::new(),
        is_cut: false,
    };
    let says = |note: LineRemark| {
        let given = GivenNote {
            note,
            commit: None,
            at: at(7),
        };
        given.is_unchanged_in(&changes)
    };
    let known = LineRemark {
        near: Some(crate::domain::Near {
            before: None,
            after: None,
            is_alone: true,
        }),
        ..note(1, "Why?")
    };
    assert_eq!(says(known.clone()), Some(false));
    let blank = LineRemark {
        code: " ".into(),
        ..known.clone()
    };
    assert_eq!(says(blank), None);
    assert_eq!(
        says(LineRemark {
            near: None,
            ..known
        }),
        None
    );
}
