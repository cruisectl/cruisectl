use super::*;
use crate::domain::given::MOST_GIVEN;
use crate::domain::samples::{at, folder_notes, given_draft, pr, pr_id, review_draft};
use crate::domain::{ChangeKind, PrState};

const PATH: &str = "src/pay.rs";

/// Each line as in a diff, from this number on both sides.
fn rows(from: u32, lines: &[&str]) -> Vec<Row> {
    let (mut old, mut new) = (from, from);
    let next = |number: &mut u32| {
        *number += 1;
        Some(*number - 1)
    };
    let rows = lines.iter().map(|line| {
        let (sign, text) = line.split_at(1);
        let (kind, old, new) = match sign {
            "+" => (RowKind::Added, None, next(&mut new)),
            "-" => (RowKind::Removed, next(&mut old), None),
            _ => (RowKind::Same, next(&mut old), next(&mut new)),
        };
        Row {
            kind,
            old,
            new,
            text: text.into(),
            named: None,
        }
    });
    rows.collect()
}

fn file(path: &str, hunks: &[Vec<Row>]) -> FileChange {
    let hunk = |lines: &Vec<Row>| Hunk {
        named: None,
        header: "@@".into(),
        lines: lines.clone(),
    };
    FileChange {
        path: path.into(),
        has_odd_path: false,
        has_odd_old_path: false,
        old_path: None,
        kind: ChangeKind::Modified,
        added: 1,
        removed: 1,
        body: ChangeBody::Rows(hunks.iter().map(hunk).collect()),
    }
}

fn changes(head: &str, files: Vec<FileChange>) -> Changes {
    Changes {
        head: Sha(head.into()),
        files,
        is_cut: false,
    }
}

fn note(rows: &[Row]) -> LineRemark {
    let rows: Vec<&Row> = rows.iter().collect();
    LineRemark::about(PATH, &rows, "Why?").expect("lines")
}

/// The same about the first rows with this code, as the user saw them in the file.
fn note_in(hunks: &[Vec<Row>], code: &str) -> LineRemark {
    let mut all = hunks.iter().flatten();
    let row = all.find(|row| row.text == code).expect("the code");
    note(std::slice::from_ref(row)).within(&file(PATH, hunks))
}

/// Where the note is after these new commits.
fn after(note: LineRemark, hunks: &[Vec<Row>]) -> Option<LineRemark> {
    let later = changes("b2", vec![file(PATH, hunks)]);
    let mut draft = draft(note).moved_to(&later);
    assert_eq!(draft.lines.len() + draft.lost.len(), 1);
    draft.lines.pop()
}

fn draft(note: LineRemark) -> ReviewDraft {
    ReviewDraft {
        of: pr_id().into(),
        head: Sha("a1".into()),
        verdict: None,
        body: String::new(),
        lines: vec![note],
        lost: Vec::new(),
        given: Vec::new(),
        folder: None,
        at: at(1),
    }
}

/// The side, the first line if there are several, and the last one.
fn place(note: &LineRemark) -> (Side, Option<u32>, u32) {
    (note.side, note.from, note.line)
}

#[test]
fn a_note_is_about_one_side_of_the_change() {
    let all = rows(10, &[" a", "-b", "-c", "+d", "+e", " f"]);
    for (range, expected, code) in [
        (0..1, (Side::New, None, 10), "a"),
        (1..2, (Side::Old, None, 11), "b"),
        (1..3, (Side::Old, Some(11), 12), "b\nc"),
        // What only went is meant, not what stands around it.
        (0..3, (Side::Old, Some(11), 12), "b\nc"),
        (3..5, (Side::New, Some(11), 12), "d\ne"),
        // Of a line that changed, the new one is meant.
        (1..5, (Side::New, Some(11), 12), "d\ne"),
        (0..6, (Side::New, Some(10), 13), "a\nd\ne\nf"),
    ] {
        let note = note(&all[range.clone()]);
        assert_eq!((place(&note), &*note.code), (expected, code), "{range:?}");
    }
    assert_eq!(LineRemark::about(PATH, &[], "Why?"), None);
}

#[test]
fn a_note_goes_along_with_its_lines() {
    let new = rows(9, &[" fn pay() {", "+let a = 1;", "+let b = 2;"]);
    let new = note(&new[1..]).within(&file(PATH, &[new]));
    let old = note_in(&[rows(9, &[" fn pay() {", "-let a = 1;"])], "let a = 1;");
    let later = rows(
        20,
        &[" fn pay() {", "-let a = 1;", "+let a = 1;", "+let b = 2;"],
    );
    let later = changes("b2", vec![file(PATH, &[rows(1, &["+use x;"]), later])]);

    let moved = draft(new).moved_to(&later);
    assert_eq!(moved.head, Sha("b2".into()));
    assert_eq!(place(&moved.lines[0]), (Side::New, Some(21), 22));
    assert_eq!(moved.lines[0].body, "Why?");
    assert_eq!(moved.lost, []);

    let moved = draft(old).moved_to(&later);
    assert_eq!(place(&moved.lines[0]), (Side::Old, None, 21));
}

#[test]
fn a_note_follows_its_file_to_another_name() {
    let line = rows(9, &[" fn pay() {", "+let a = 1;"]);
    let renamed = FileChange {
        old_path: Some(PATH.into()),
        ..file("src/cash.rs", std::slice::from_ref(&line))
    };

    let note = note_in(std::slice::from_ref(&line), "let a = 1;");
    let moved = draft(note).moved_to(&changes("b2", vec![renamed]));

    assert_eq!(moved.lines[0].path, "src/cash.rs");
}

/// It must not stand at lines that the user didn't mean.
#[test]
fn a_note_without_a_certain_place_is_lost_but_kept() {
    let line = rows(9, &["+fn pay() {", "+return None;"]);
    let note = note_in(std::slice::from_ref(&line), "return None;");
    let too_large = FileChange {
        body: ChangeBody::TooLarge,
        ..file(PATH, &[])
    };
    for later in [
        vec![],
        vec![file("src/other.rs", std::slice::from_ref(&line))],
        vec![file(PATH, &[rows(9, &["+fn pay() {", "+return Some(1);"])])],
        // It only went, or didn't.
        vec![file(PATH, &[rows(9, &["-fn pay() {", "-return None;"])])],
        vec![file(
            PATH,
            &[line.clone(), rows(30, &["+fn pay() {", "+return None;"])],
        )],
        vec![too_large],
    ] {
        let moved = draft(note.clone()).moved_to(&changes("b2", later));
        assert_eq!(
            (&moved.lines[..], &moved.lost[..]),
            (&[][..], &[note.clone()][..])
        );
        // It stays lost when more commits come.
        let again = moved.moved_to(&changes(
            "c3",
            vec![file(PATH, std::slice::from_ref(&line))],
        ));
        assert_eq!((again.lines.len(), again.lost.len()), (0, 1));
    }

    let unknown = LineRemark {
        code: String::new(),
        ..note
    };
    let blank = changes("b2", vec![file(PATH, &[rows(10, &["+"])])]);
    assert_eq!(draft(unknown).moved_to(&blank).lost.len(), 1);
}

#[test]
fn nothing_moves_at_the_same_commit() {
    let line = rows(10, &["+let a = 1;"]);
    let before = draft(note_in(&[line], "let a = 1;"));

    let after = before.clone().moved_to(&changes("a1", Vec::new()));

    assert_eq!(after, before);
}

const OK: &str = "    return Ok(());";

/// The line of the note is gone, and another one reads the same.
#[test]
fn a_note_never_goes_to_other_code_that_reads_the_same() {
    let first = rows(10, &["+if is_admin(user) {", "+    return Ok(());", "+}"]);
    let second = rows(50, &["+if is_owner(user) {", "+    return Ok(());", "+}"]);
    let note = note_in(&[first.clone(), second.clone()], OK);
    assert_eq!(note.line, 11);
    assert_eq!(after(note, std::slice::from_ref(&second)), None);

    // One line beside it is the same there too.
    let first_with = |after| rows(10, &["+if is_admin(user) {", "+    return Ok(());", after]);
    let other = rows(
        50,
        &["+if is_admin(user) {", "+    return Ok(());", "+log();"],
    );
    let note = note_in(&[first_with("+audit();"), other.clone()], OK);
    assert_eq!(after(note, &[other]), None);

    // It was there only once, and then others wrote the same elsewhere.
    let note = note_in(std::slice::from_ref(&first), OK);
    assert_eq!(after(note.clone(), std::slice::from_ref(&second)), None);

    // Nobody knows about a note of an older version whether it was there only once.
    let old = LineRemark {
        near: None,
        file: None,
        ..note
    };
    assert_eq!(after(old, &[first]), None);
}

/// So ends nearly every function, and the brackets there say nothing.
#[test]
fn a_note_between_brackets_stays_with_its_function() {
    const END: &str = "    Ok(())";
    let function = |from, name: &str, says: &str| {
        let head = format!("+fn {name}() {{");
        let says = format!("+        {says};");
        rows(
            from,
            &[&head, "+    if ok {", &says, "+    }", "+    Ok(())", "+}"],
        )
    };
    let both = |from| {
        [
            function(from, "pay", "charge()"),
            function(from + 70, "refund", "give_back()"),
        ]
    };
    let note = note_in(&both(10), END);
    assert_eq!(note.line, 14);
    assert_eq!(after(note.clone(), &both(10)[1..]), None);
    let alone = note_in(&both(10)[..1], END);
    assert_eq!(after(alone, &both(10)[1..]), None);
    let moved = after(note, &both(20)).expect("a place");
    assert_eq!((moved.line, moved.written_at), (24, Some(14)));

    // Nothing else shows where it was.
    let bare = |from| rows(from, &["+    }", "+    Ok(())", "+}"]);
    let note = note_in(&[bare(10)], END);
    assert_eq!(after(note, &[bare(80)]), None);

    // The shown part ends behind the note, and in another one more follows.
    let cut = |from| rows(from, &["+    log();", "+    Ok(())", "+}"]);
    let longer = |from| {
        rows(
            from,
            &["+    log();", "+    Ok(())", "+}", "+fn refund() {"],
        )
    };
    let note = note_in(&[cut(10), longer(80)], END);
    assert_eq!(after(note, &[cut(80)]), None);
}

#[test]
fn a_note_goes_along_if_its_line_only_moved() {
    let first = |from| rows(from, &["+if is_admin(user) {", "+    return Ok(());", "+}"]);
    let second = |from| rows(from, &["+if is_owner(user) {", "+    return Ok(());", "+}"]);
    let note = note_in(&[first(10), second(50)], OK);

    let moved = after(note, &[first(20), second(60)]).expect("a place");

    assert_eq!((moved.line, moved.written_at), (21, Some(11)));
    // Once more, and back.
    let again = after(moved, &[first(30), second(70)]).expect("a place");
    assert_eq!((again.line, again.written_at), (31, Some(11)));
    let back = after(again, &[first(10), second(50)]).expect("a place");
    assert_eq!((back.line, back.written_at), (11, None));
}

/// One line beside it changed, but the other one still tells where it is.
#[test]
fn a_note_goes_along_if_one_line_beside_it_is_the_same() {
    let before = rows(10, &["+fn pay() {", "+    charge();", "+    log();"]);
    let note = note_in(&[before], "    charge();");
    for (new, line) in [
        (
            &["+fn pay() {", "+    charge();", "+    audit();"][..],
            Some(11),
        ),
        (
            &["+fn refund() {", "+    charge();", "+    log();"],
            Some(11),
        ),
        (&["+fn refund() {", "+    charge();", "+    audit();"], None),
    ] {
        let moved = after(note.clone(), &[rows(10, new)]);
        assert_eq!(moved.map(|note| note.line), line, "{new:?}");
    }
    // A bracket is beside a lot of lines.
    let before = rows(10, &["+fn pay() {", "+    charge();", "+}"]);
    let note = note_in(&[before], "    charge();");
    let new = rows(10, &["+fn refund() {", "+    charge();", "+}"]);
    assert_eq!(after(note, &[new]), None);
}

/// Two of them can't be told apart, whatever stands beside them.
#[test]
fn a_note_at_one_of_two_same_places_is_lost() {
    let same = |from| rows(from, &["+if ok {", "+    return Ok(());", "+}"]);
    let note = note_in(&[same(10), same(50)], OK);
    assert_eq!(note.near, None);
    assert_eq!(after(note, &[same(10)]), None);
}

fn branch() -> NotedBranch {
    NotedBranch::new(&pr().id.repo, &pr().branch)
}

fn numbered(number: u32, state: PrState) -> Pr {
    let id = PrId { number, ..pr().id };
    Pr { id, state, ..pr() }
}

#[test]
fn only_a_pull_request_of_this_branch_shows_its_folder() {
    let open = numbered(12, PrState::Open);
    let found = |pr: Pr| branch().open_pr(&[pr]).is_some();
    assert!(found(open.clone()));
    // GitHub doesn't tell capital letters in the name of a repo apart.
    let mut same = open.clone();
    same.id.repo = same.id.repo.to_uppercase();
    assert!(found(same));

    let mut fork = open.clone();
    fork.branch = format!("someone:{}", fork.branch);
    let mut other = open.clone();
    other.id.repo = "shop/web".into();
    for wrong in [fork, other, numbered(12, PrState::Closed(at(5)))] {
        assert!(!found(wrong.clone()), "{wrong:?}");
    }
}

#[test]
fn an_open_pull_request_comes_first_and_then_the_newest_one() {
    let since = PrState::Merged(at(9));
    for (prs, expected) in [
        (vec![(12, PrState::Open), (14, PrState::Open)], Some(14)),
        (vec![(12, PrState::Open), (14, since)], Some(12)),
        (vec![(14, since), (12, since)], Some(14)),
        (vec![(14, PrState::Merged(at(3)))], None),
        (vec![(14, PrState::Closed(at(9)))], None),
    ] {
        let all = prs.iter().map(|(number, state)| numbered(*number, *state));
        let all: Vec<Pr> = all.collect();
        let found = branch().pr_for_notes(&all, at(5));
        assert_eq!(found.map(|id| id.number), expected, "{prs:?}");
    }
}

fn branch_of(draft: &ReviewDraft) -> NotedBranch {
    match &draft.of {
        NotesOf::Folder(branch) => branch.clone(),
        NotesOf::Pr(id) => panic!("{id:?}"),
    }
}

/// Its text is about the pull request, so it stays there.
#[test]
fn notes_go_back_to_a_folder_without_the_text_of_the_review() {
    let on_pr = ReviewDraft {
        folder: Some(branch_of(&folder_notes())),
        ..review_draft()
    };
    let back = on_pr.clone().moved_onto(folder_notes().of, None);
    assert_eq!(back, folder_notes());

    let rest = on_pr.clone().without_notes().expect("a text");
    assert_eq!((rest.body, rest.verdict), (on_pr.body, on_pr.verdict));
    assert!(rest.lines.is_empty() && rest.lost.is_empty() && rest.folder.is_none());
    assert_eq!(folder_notes().without_notes(), None);
}

#[test]
fn notes_that_move_keep_all_that_is_there() {
    let on_folder = || {
        let given = given_draft();
        ReviewDraft {
            lost: review_draft().lost,
            given: given.given,
            at: at(8),
            ..folder_notes()
        }
    };
    let new = on_folder().moved_onto(pr_id().into(), None);
    let expected = ReviewDraft {
        of: pr_id().into(),
        folder: Some(branch_of(&on_folder())),
        ..on_folder()
    };
    assert_eq!(new, expected);

    let count = |draft: &ReviewDraft| (draft.lines.len(), draft.lost.len(), draft.given.len());
    // About the same files, their lines are the same as well.
    let given_at = |time, count| {
        let given = given_draft().given.into_iter().cycle().take(count);
        given.map(move |given| GivenNote {
            at: at(time),
            ..given
        })
    };
    let there = || ReviewDraft {
        given: given_at(5, 2).collect(),
        ..review_draft()
    };
    let same = on_folder().moved_onto(pr_id().into(), Some(there()));
    assert_eq!(count(&same), (4, 2, 4));
    assert!(same.given.is_sorted_by_key(|given| given.at));
    assert_eq!((same.body, same.verdict), (there().body, there().verdict));
    assert_eq!(same.at, at(8));

    let newer = || ReviewDraft {
        head: Sha("b2".into()),
        ..there()
    };
    let other = on_folder().moved_onto(pr_id().into(), Some(newer()));
    assert_eq!((count(&other), other.head), ((2, 4, 4), newer().head));

    // What an agent got knows its own commit, so nothing speaks against the places.
    let only_given = ReviewDraft {
        lines: Vec::new(),
        lost: Vec::new(),
        body: String::new(),
        ..newer()
    };
    let moved = on_folder().moved_onto(pr_id().into(), Some(only_given));
    assert_eq!((count(&moved), moved.head), ((2, 1, 4), on_folder().head));

    // A text or a lost note belongs to the commit that is there.
    let only = |body: &str, lost| ReviewDraft {
        lines: Vec::new(),
        lost,
        body: body.into(),
        ..newer()
    };
    for there in [only("Fine.", Vec::new()), only("", review_draft().lost)] {
        let moved = on_folder().moved_onto(pr_id().into(), Some(there));
        assert_eq!((moved.lines.len(), moved.head), (0, newer().head));
    }

    // The oldest go first.
    let many = ReviewDraft {
        given: given_at(5, MOST_GIVEN).collect(),
        ..there()
    };
    let moved = on_folder().moved_onto(pr_id().into(), Some(many));
    assert_eq!(moved.given.len(), MOST_GIVEN);
    assert_eq!(moved.given.last(), on_folder().given.last());
}

/// The ID of a work folder changes with each of its files. Nothing beside such a line tells it
/// from others, but nothing has touched its file either.
#[test]
fn a_note_stays_while_its_file_is_the_same() {
    let only = [rows(1, &["-total();"])];
    let note = note_in(&only, "total();");
    assert_eq!(note.near, None);

    let moved = after(note.clone(), &only).expect("a place");
    assert_eq!(moved, note);

    let changed = [rows(1, &["-total();"]), rows(9, &["+log();"])];
    assert_eq!(after(note.clone(), &changed), None);
    let renamed = FileChange {
        old_path: Some(PATH.into()),
        ..file("src/new.rs", &only)
    };
    let moved = draft(note).moved_to(&changes("b2", vec![renamed]));
    assert_eq!(moved.lines[0].path, "src/new.rs");
}

/// An agent can take back what it did. In a review, the words of a lost note may be in the text.
#[test]
fn a_lost_note_goes_back_to_its_lines_in_a_folder() {
    let with = [rows(1, &[" fn pay() {", "+    charge();", " }"])];
    let without = [rows(1, &[" fn pay() {", "+    refund();", " }"])];
    let note = note_in(&with, "    charge();");
    for (of, is_back) in [
        (NotesOf::Folder(branch()), true),
        (NotesOf::Pr(pr_id()), false),
    ] {
        let draft = ReviewDraft {
            of,
            ..draft(note.clone())
        };
        let lost = draft.moved_to(&changes("b2", vec![file(PATH, &without)]));
        assert_eq!((lost.lines.len(), lost.lost.len()), (0, 1));
        // Also if it got lost only now, and stands for the same files.
        for head in ["b2", "c3"] {
            let later = changes(head, vec![file(PATH, &with)]);
            let back = lost.clone().moved_to(&later);
            assert_eq!(back.lines == [note.clone()], is_back, "{head}");
            assert_eq!(back.lost.is_empty(), is_back, "{head}");
            assert_eq!(back.head, later.head);
        }
    }
}
