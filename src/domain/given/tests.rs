use super::*;
use crate::domain::samples::{at, review_draft, sha};
use crate::domain::{ChangeKind, FileChange, Hunk, Near, Row};

const SESSION: Uuid = Uuid::from_u128(77);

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
        is_wanted: false,
    }
}

#[test]
fn a_given_note_stays_here_but_not_for_github() {
    let draft = draft(&[1, 2], &[3, 4]);
    let lost = Noted {
        commit: None,
        ..noted(note(3, "Why?"))
    };
    let all = [noted(note(2, "Why?")), lost];
    let now = draft.with_given(&all, SESSION, at(7));
    assert_eq!((lines(&now.lines), lines(&now.lost)), (vec![1], vec![4]));
    assert_eq!(given(&now), [(2, Some(sha()), at(7)), (3, None, at(7))]);
    assert!(now.given.iter().all(|one| one.session == Some(SESSION)));
}

#[test]
fn a_note_with_another_text_is_not_the_given_one() {
    let now = draft(&[1], &[]).with_given(&[noted(note(1, "Changed meanwhile"))], SESSION, at(7));
    assert_eq!((lines(&now.lines), given(&now)), (vec![1], vec![]));
}

/// Its lines have moved, and it went to another agent.
#[test]
fn a_note_that_is_given_again_is_there_once_with_its_new_place() {
    let both = [note(1, "Why?"), note(2, "Why?")].map(noted);
    let once = draft(&[1, 2], &[]).with_given(&both, SESSION, at(7));
    let another = Uuid::from_u128(78);
    let moved = Noted {
        note: LineRemark {
            line: 9,
            ..note(1, "Why?")
        },
        commit: Some(Sha("another".into())),
        may_not_fit: false,
        is_wanted: false,
    };
    let twice = once.with_given(&[moved], another, at(8));
    let expected = [
        (2, Some(sha()), at(7)),
        (9, Some(Sha("another".into())), at(8)),
    ];
    assert_eq!(given(&twice), expected);
    let sessions = twice.given.iter().map(|one| one.session);
    assert!(sessions.eq([Some(SESSION), Some(another)]));
}

#[test]
fn only_the_oldest_given_notes_go() {
    let all: Vec<u32> = (1..=u32::try_from(MOST_GIVEN).expect("small") + 2).collect();
    let draft = draft(&all, &[]);
    let notes: Vec<Noted> = draft.lines.iter().cloned().map(noted).collect();
    let now = draft.with_given(&notes, SESSION, at(7));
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
        is_wanted: false,
    };
    let text = notes_in_words(&[noted(first), second]);
    let short = sha().short();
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

/// The user has to see what is hidden, but it must not hide a token either.
#[test]
fn hidden_signs_have_a_name_unless_they_part_a_token() {
    let token = format!("ghp_{}\u{202e}{}", "a1B2".repeat(5), "c3D4".repeat(4));
    let odd = LineRemark {
        code: "let a\u{200b} = 1;\n\tpay();".into(),
        ..note(1, "safe\u{202e}evil")
    };
    let text = notes_in_words(&[noted(odd), noted(note(2, &format!("Not {token}")))]);
    assert!(text.contains("let a<U+200B> = 1;"), "{text}");
    assert!(text.contains("safe<U+202E>evil"), "{text}");
    assert!(
        text.contains("Not (hidden)") && !text.contains("c3D4"),
        "{text}"
    );
}

/// What a file with these new lines says about the note on `pay();`, which stood between
/// `let a = 1;` and `let b = 2;`.
fn since(rows: &[&str]) -> Option<LinesSince> {
    let rows = rows.iter().zip(1..).map(|(text, number)| Row {
        kind: RowKind::Added,
        old: None,
        new: Some(number),
        text: (*text).into(),
        named: None,
    });
    let hunk = Hunk {
        named: None,
        header: "@@".into(),
        lines: rows.collect(),
    };
    known().since(&changes(ChangeBody::Rows(vec![hunk])))
}

fn known() -> GivenNote {
    GivenNote {
        note: LineRemark {
            near: Some(Near {
                before: Some("let a = 1;".into()),
                after: Some("let b = 2;".into()),
                is_alone: true,
            }),
            ..note(1, "Why?")
        },
        commit: None,
        session: Some(SESSION),
        at: at(7),
    }
}

fn changes(body: ChangeBody) -> Changes {
    let file = FileChange {
        path: "src/pay.rs".into(),
        has_odd_path: false,
        has_odd_old_path: false,
        old_path: None,
        kind: ChangeKind::Modified,
        added: 1,
        removed: 0,
        body,
    };
    Changes {
        head: sha(),
        files: vec![file],
        is_cut: false,
    }
}

#[test]
fn lines_have_only_changed_if_the_change_shows_it() {
    let same = since(&["let a = 1;", "pay();", "let b = 2;"]);
    assert!(matches!(same, Some(LinesSince::Same(note)) if note.line == 2));
    for changed in [
        &["let a = 1;", "refund();", "let b = 2;"][..],
        &["let a = 1;", "let b = 2;"],
    ] {
        assert_eq!(
            since(changed),
            Some(LinesSince::MayHaveChanged),
            "{changed:?}"
        );
    }
    // The part ends before the place, or begins behind it, or is about something else.
    for elsewhere in [
        &["let a = 1;", "refund();"][..],
        &["refund();", "let b = 2;"],
        &["let b = 2;", "refund();", "let a = 1;"],
        &["other();"],
        &[],
    ] {
        let expected = Some(LinesSince::NotInChange);
        assert_eq!(since(elsewhere), expected, "{elsewhere:?}");
    }
    // It could be this one or another.
    assert_eq!(since(&["pay();", "other();", "pay();"]), None);
}

/// A line that the change took away, and that isn't gone any more.
#[test]
fn lines_that_were_gone_can_not_have_changed() {
    let mut old = known();
    old.note.side = Side::Old;
    let row = |(number, text): (u32, &str)| Row {
        kind: RowKind::Same,
        old: Some(number),
        new: Some(number),
        text: text.into(),
        named: None,
    };
    let hunk = Hunk {
        named: None,
        header: "@@".into(),
        lines: [(1, "let a = 1;"), (2, "pay();"), (3, "let b = 2;")]
            .map(row)
            .into(),
    };
    let since = old.since(&changes(ChangeBody::Rows(vec![hunk])));
    assert_eq!(since, Some(LinesSince::NotInChange));
}

#[test]
fn what_could_not_be_read_says_nothing_about_the_lines() {
    for body in [
        ChangeBody::TooLarge,
        ChangeBody::Binary,
        ChangeBody::NoPatch,
        ChangeBody::Unreadable,
    ] {
        assert_eq!(known().since(&changes(body.clone())), None, "{body:?}");
    }
    let rest = Row {
        kind: RowKind::Cut,
        old: None,
        new: None,
        text: "More lines were left out.".into(),
        named: None,
    };
    let cut = Hunk {
        named: None,
        header: "@@".into(),
        lines: vec![rest],
    };
    let cut = changes(ChangeBody::Rows(vec![cut]));
    assert_eq!(known().since(&cut), None);

    let renamed = known().since(&changes(ChangeBody::OnlyRenamed));
    assert_eq!(renamed, Some(LinesSince::NotInChange));

    let mut gone = changes(ChangeBody::OnlyRenamed);
    gone.files.clear();
    assert_eq!(known().since(&gone), Some(LinesSince::FileNotInChange));
    gone.is_cut = true;
    assert_eq!(known().since(&gone), None);
}

/// Without the lines around it, the same line somewhere else would look like it.
#[test]
fn a_note_that_can_not_be_found_again_says_nothing_about_its_lines() {
    let empty = changes(ChangeBody::Rows(Vec::new()));
    let mut blank = known();
    blank.note.code = " ".into();
    let mut alone = known();
    alone.note.near = None;
    assert_eq!((blank.since(&empty), alone.since(&empty)), (None, None));
}

/// Nobody could find such a commit.
#[test]
fn a_message_calls_no_files_a_commit() {
    let in_words = |commit| {
        let one = Noted {
            commit: Some(commit),
            ..noted(note(3, "Why?"))
        };
        notes_in_words(&[one])
    };
    let id = "8c2f5b7e01d94a63";
    assert!(in_words(Sha(id.into())).contains("8c2f5b7"));
    let words = in_words(Sha::of_files(id));
    assert!(
        !words.contains("8c2f5b7") && !words.contains(", in"),
        "{words}"
    );
}
