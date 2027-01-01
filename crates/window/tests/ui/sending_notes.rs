//! Notes on lines go back to the agent together with a text, and never to GitHub.

use crossterm::event::KeyCode;
use cruisectl::domain::work::{Hold, MessageIs, Noted, Phase, UserWish, WorkRequest, WorkView};
use cruisectl::domain::*;
use cruisectl::protocol::{ActionOutcome, DraftRequest, ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::chosen_row::{is_in_text, read};
use super::detail_support::*;
use super::support::*;
use super::works_support::*;

const NUMBER: u32 = 85;
const PATH: &str = "src/pay.rs";
const TAB: KeyCode = KeyCode::Tab;

fn work() -> Snapshot {
    one(|work| {
        work.pr = Some(pr_id(NUMBER));
        work.phase = Phase::Clean;
        work.since = ago(9);
    })
}

fn head() -> Sha {
    pr_in(&mut snapshot(), NUMBER).head.clone()
}

fn note(id: u128, body: &str) -> LineRemark {
    LineRemark {
        id: uuid::Uuid::from_u128(id),
        path: PATH.into(),
        side: Side::New,
        line: 10 + u32::try_from(id).expect("small"),
        from: None,
        code: format!("let x{id} = pay();"),
        near: Some(Near {
            before: Some("fn pay() {".into()),
            after: None,
            is_alone: true,
        }),
        file: None,
        written_at: None,
        body: body.into(),
    }
}

fn draft(lines: Vec<LineRemark>, lost: Vec<LineRemark>) -> ReviewDraft {
    ReviewDraft {
        given: Vec::new(),
        folder: None,
        of: pr_id(NUMBER).into(),
        head: head(),
        verdict: None,
        body: String::new(),
        lines,
        lost,
        at: now(),
    }
}

/// The form in which the user tells the agent what to do, with these notes on the computer.
pub fn form(notes: Option<ReviewDraft>) -> Ui {
    form_and_next(notes).0
}

fn form_and_next(notes: Option<ReviewDraft>) -> (Ui, Vec<Effect>) {
    let mut ui = open_work(work(), red_page());
    ui.size = (80, 24);
    let effects = ui.keys("C");
    let next = has_notes(&mut ui, &effects, notes);
    (ui, next)
}

fn sent(effects: &[Effect]) -> UserWish {
    match asked_once(effects).1 {
        WorkRequest::Tell { work, seen, what } => {
            assert_eq!((work, seen), (id(1), ago(9)));
            what
        }
        other => panic!("{other:?}"),
    }
}

fn as_sent(note: LineRemark, commit: Option<Sha>, may_not_fit: bool) -> Noted {
    Noted {
        is_wanted: false,
        note,
        commit,
        may_not_fit,
    }
}

fn wish(text: &str, notes: Vec<Noted>) -> UserWish {
    UserWish::SendNotes {
        text: text.into(),
        notes,
    }
}

#[track_caller]
fn shows(ui: &Ui, texts: &[&str]) {
    for text in texts {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

#[test]
fn notes_go_along_with_the_text() {
    let mut ui = form(Some(draft(
        vec![note(1, "Rename it"), note(2, "Why?")],
        vec![],
    )));
    insta::assert_snapshot!(ui.text());
    ui.keys("Also for Visa");
    let here = |note| as_sent(note, Some(head()), false);
    let expected = vec![here(note(1, "Rename it")), here(note(2, "Why?"))];
    assert_eq!(sent(&ui.ctrl('s')), wish("Also for Visa", expected));
}

/// What is on a line is always for the code.
#[test]
fn with_notes_a_text_is_an_order_also_after_a_refused_answer() {
    let mut s = work();
    works_in(&mut s)[0].message_is = MessageIs::AboutAnswer;
    let mut ui = open_work(s, red_page());
    let effects = ui.keys("C");
    let only_how = "This text only tells the agent how to answer.";
    assert!(ui.shows(only_how), "{}", ui.text());
    has_notes(
        &mut ui,
        &effects,
        Some(draft(vec![note(1, "Rename it")], vec![])),
    );
    assert!(!ui.shows(only_how), "{}", ui.text());
}

#[test]
fn notes_need_no_text() {
    let mut ui = form(Some(draft(vec![note(1, "Rename it")], vec![])));
    let expected = vec![as_sent(note(1, "Rename it"), Some(head()), false)];
    assert_eq!(sent(&ui.ctrl('s')), wish("", expected));
}

#[test]
fn a_text_with_a_login_goes_out_with_its_notes_only_after_a_yes() {
    let mut ui = form(Some(draft(vec![note(1, "Rename it")], vec![])));
    let text = format!("Use {}", token());
    ui.keys(&text);
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    shows(&ui, &["Send it to the agent anyway?"]);
    let expected = vec![as_sent(note(1, "Rename it"), Some(head()), false)];
    assert_eq!(sent(&ui.keys("y")), wish(&text, expected));
}

/// The agent would only get the mark, and the user would wonder why it can't do it.
#[test]
fn a_note_with_a_login_goes_out_only_after_a_yes() {
    let secret = format!("Send {}", token());
    let notes = || vec![note(1, "Rename it"), note(2, &secret)];
    let expected = || {
        let notes = notes().into_iter();
        let notes = notes.map(|note| as_sent(note, Some(head()), false));
        notes.collect::<Vec<_>>()
    };
    let hides = "The agent gets (hidden) in its place";

    let mut ui = form(Some(draft(notes(), vec![])));
    ui.keys("Round down");
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    shows(&ui, &["Send your notes anyway?", hides]);
    assert!(!ui.shows("goes out as it is"), "{}", ui.text());
    insta::assert_snapshot!(ui.text());
    assert_eq!(sent(&ui.keys("y")), wish("Round down", expected()));

    // The text goes out with it, and the notes without.
    let mut ui = form(Some(draft(notes(), vec![])));
    ui.keys(&secret);
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    shows(
        &ui,
        &["Send it to the agent anyway?", "goes out as it is", hides],
    );
    ui.keys("n");
    shows(&ui, &["Nothing was sent."]);

    // One that stays here doesn't matter.
    let mut ui = form(Some(draft(notes(), vec![])));
    ui.click("[x] src/pay.rs:12");
    let expected = expected()[..1].to_vec();
    assert_eq!(sent(&ui.ctrl('s')), wish("", expected));
}

#[test]
fn a_note_can_be_left_out_with_keys_and_mouse() {
    let notes = || Some(draft(vec![note(1, "Rename it"), note(2, "Why?")], vec![]));
    let first = || wish("", vec![as_sent(note(1, "Rename it"), Some(head()), false)]);

    let mut ui = form(notes());
    ui.key(KeyCode::BackTab);
    ui.key(KeyCode::Down);
    ui.keys(" ");
    shows(
        &ui,
        &["1 of 2 go along", "[x] src/pay.rs:11", "[ ] src/pay.rs:12"],
    );
    assert_eq!(sent(&ui.ctrl('s')), first());

    let mut ui = form(notes());
    ui.click("[x] src/pay.rs:12");
    shows(&ui, &["[ ] src/pay.rs:12"]);
    // The text still has the keys.
    ui.keys("a b");
    shows(&ui, &["a b", "[x] src/pay.rs:11"]);
    ui.click("[ ] src/pay.rs:12");
    ui.click("[x] src/pay.rs:12");
    let UserWish::SendNotes { notes, .. } = sent(&ui.ctrl('s')) else {
        panic!("no notes");
    };
    assert_eq!(notes.len(), 1);

    // A double click is one yes or no.
    let mut ui = form(Some(notes_of(1)));
    ui.double_click("[x] src/pay.rs:11");
    shows(&ui, &["[ ] src/pay.rs:11"]);
}

pub fn notes_of(count: u128) -> ReviewDraft {
    let notes = (1..=count).map(|id| note(id, &format!("Note {id}")));
    draft(notes.collect(), vec![])
}

#[test]
fn without_a_note_only_the_text_goes() {
    let mut ui = form(None);
    assert!(!ui.shows("go along"), "{}", ui.text());
    assert!(!ui.shows("Space "), "{}", ui.text());
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    shows(&ui, &["Write something first."]);
    // Once round, since there is only the text and the last row.
    ui.key(TAB);
    ui.key(TAB);
    ui.keys("Round down");
    assert_eq!(sent(&ui.ctrl('s')), UserWish::SendBack("Round down".into()));

    let mut ui = form(Some(notes_of(1)));
    ui.click("[x] src/pay.rs:11");
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    shows(&ui, &["Write something first."]);
    ui.keys("Round down");
    assert_eq!(sent(&ui.ctrl('s')), UserWish::SendBack("Round down".into()));
}

/// Its line isn't in the changes any more, so it says something wrong perhaps.
#[test]
fn a_note_that_may_not_fit_goes_only_if_the_user_wants_it() {
    let mut ui = form(Some(draft(
        vec![note(1, "Rename it")],
        vec![note(2, "Why?")],
    )));
    shows(
        &ui,
        &["[ ] src/pay.rs:12 (the code has changed) Why?", "1 of 2"],
    );
    ui.click("[ ] src/pay.rs:12");
    let expected = vec![
        as_sent(note(1, "Rename it"), Some(head()), false),
        as_sent(note(2, "Why?"), None, true),
    ];
    assert_eq!(sent(&ui.ctrl('s')), wish("", expected));
}

/// Only the line of the first note is still there, further down.
fn new_changes() -> Changes {
    let row = |new, text: &str| Row {
        kind: RowKind::Added,
        old: None,
        new: Some(new),
        text: text.into(),
        named: None,
    };
    let hunk = Hunk {
        named: None,
        header: "@@".into(),
        lines: vec![row(40, "fn pay() {"), row(41, "let x1 = pay();")],
    };
    let file = FileChange {
        path: PATH.into(),
        has_odd_path: false,
        has_odd_old_path: false,
        old_path: None,
        kind: ChangeKind::Modified,
        added: 2,
        removed: 0,
        body: ChangeBody::Rows(vec![hunk]),
    };
    Changes {
        head: head(),
        files: vec![file],
        is_cut: false,
    }
}

/// The changes say where the notes belong now. Until they are here, nobody knows.
#[test]
fn notes_on_an_older_commit_find_their_lines_first() {
    let old = ReviewDraft {
        head: Sha("0ld".into()),
        ..draft(vec![note(1, "Rename it"), note(2, "Why?")], vec![])
    };
    let (mut ui, next) = form_and_next(Some(old.clone()));
    shows(
        &ui,
        &["0 of 2", "[ ] src/pay.rs:11 (the code may have changed)"],
    );
    let mut looks = next.iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::Look { ask, at }) => Some((*ask, at.clone())),
        _ => None,
    });
    let (ask, at) = looks.next().expect("a question about the changes");
    assert_eq!(at, Subject::Changes(pr_id(NUMBER)));
    let answer = Ok(Box::new(Content::Changes(new_changes())));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    shows(
        &ui,
        &[
            "1 of 2",
            "[x] src/pay.rs:41",
            "[ ] src/pay.rs:12 (the code has changed)",
        ],
    );
    let moved = LineRemark {
        line: 41,
        written_at: Some(11),
        ..note(1, "Rename it")
    };
    let moved = moved.within(&new_changes().files[0]);
    let effects = ui.ctrl('s');
    let expected = || wish("", vec![as_sent(moved.clone(), Some(head()), false)]);
    assert_eq!(sent(&effects), expected());

    // The places are known already when it reads the notes again.
    let refused = ActionOutcome::Failed("The disk is full.".into());
    ui.app.on_message(outcome(asked_once(&effects).0, refused));
    let effects = ui.ctrl('s');
    let next = has_notes(&mut ui, &effects, Some(old));
    assert_eq!(sent(&next), expected());
}

#[test]
fn nothing_goes_before_the_notes_are_here() {
    let mut ui = open_work(work(), red_page());
    let effects = ui.keys("C");
    ui.keys("Round down");
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    shows(&ui, &["Wait until your notes are here."]);
    has_notes(&mut ui, &effects, Some(notes_of(1)));
    assert!(matches!(sent(&ui.ctrl('s')), UserWish::SendNotes { .. }));
}

/// The text of the user must not wait for a disk that is broken.
#[test]
fn notes_that_can_not_be_read_are_never_shown_as_none() {
    let mut ui = open_work(work(), red_page());
    let effects = ui.keys("C");
    let (ask, _) = draft_ask(&effects);
    let answer = Err("The disk is broken.".into());
    ui.app.on_message(ToUi::Draft { ask, answer });
    ui.buffer();
    ui.app.on_tick(now());
    shows(
        &ui,
        &["Your notes on lines can't be read, so they stay here."],
    );
    ui.keys("Round down");
    assert_eq!(sent(&ui.ctrl('s')), UserWish::SendBack("Round down".into()));
}

/// Another window was faster. The user has to see what goes before it does.
#[test]
fn notes_that_have_changed_are_read_again_before_they_go() {
    let mut ui = form(Some(notes_of(1)));
    ui.keys("Round down");
    let (id, _) = asked_once(&ui.ctrl('s'));
    let refused = ActionOutcome::Failed("Your notes have changed since.".into());
    ui.app.on_message(outcome(id, refused));
    shows(&ui, &["Round down", "Note 1"]);

    let effects = ui.ctrl('s');
    assert_eq!(asked_for(&effects), []);
    let next = has_notes(&mut ui, &effects, Some(notes_of(2)));
    assert_eq!(asked_for(&next), []);
    shows(
        &ui,
        &["Round down", "Note 2", "Your notes have changed meanwhile."],
    );
    let UserWish::SendNotes { notes, .. } = sent(&ui.ctrl('s')) else {
        panic!("no notes");
    };
    assert_eq!(notes.len(), 2);

    // If they are the same, something else was in the way, and nobody has to press it twice.
    let mut ui = form(Some(notes_of(1)));
    let (id, _) = asked_once(&ui.ctrl('s'));
    let refused = ActionOutcome::Failed("The disk is full.".into());
    ui.app.on_message(outcome(id, refused));
    let effects = ui.ctrl('s');
    let next = has_notes(&mut ui, &effects, Some(notes_of(1)));
    assert!(matches!(sent(&next), UserWish::SendNotes { .. }));
}

#[test]
fn a_long_list_moves_with_the_cursor() {
    let mut ui = form(Some(notes_of(9)));
    shows(&ui, &["9 of 9 go along", "Note 1", "Note 4"]);
    assert!(!ui.shows("Note 5"), "{}", ui.text());
    ui.key(KeyCode::BackTab);
    for _ in 0..20 {
        ui.key(KeyCode::Down);
    }
    shows(&ui, &["Note 6", "Note 9"]);
    ui.key(KeyCode::Enter);
    shows(&ui, &["8 of 9 go along", "[ ] src/pay.rs:19"]);
    // The text has the keys again.
    ui.key(TAB);
    ui.keys("x y");
    shows(&ui, &["x y", "8 of 9"]);
}

/// What others wrote can stand in a path, and a note can have several lines.
#[test]
fn a_note_stays_in_its_row() {
    let bad = LineRemark {
        path: "src/\u{1b}[31mpay.rs".into(),
        from: Some(3),
        ..note(1, "One\n\nTwo\u{202e}")
    };
    let ui = form(Some(draft(vec![bad], vec![])));
    shows(&ui, &["[x] src/[31mpay.rs:3-11 One Two"]);
}

/// Notes stay on this computer, so only a text could get lost.
#[test]
fn leaving_the_form_keeps_the_notes_without_a_question() {
    let mut ui = form(Some(notes_of(1)));
    ui.key(ESC);
    assert!(!ui.shows("go along"), "{}", ui.text());
    assert!(!ui.shows("Please confirm"), "{}", ui.text());
}

/// Whoever has written none on its files answers at once.
#[test]
fn an_answer_without_a_pull_request_asks_for_no_notes() {
    let s = one(|work| {
        work.pr = None;
        work.hold = Some(Hold::Paused);
        work.since = ago(9);
    });
    let mut ui = open_work(s, red_page());
    let effects = ui.keys("C");
    let is_draft = |effect: &Effect| {
        matches!(
            effect,
            Effect::Send(ToEngine::Draft {
                request: DraftRequest::Read(_),
                ..
            })
        )
    };
    assert!(!effects.iter().any(is_draft), "{effects:?}");
    ui.keys("Go");
    assert_eq!(sent(&ui.ctrl('s')), UserWish::SendBack("Go".into()));
}

#[test]
fn what_is_pasted_or_clicked_goes_into_the_text() {
    let mut ui = form(Some(notes_of(2)));
    ui.key(TAB);
    ui.app.on_paste("Round down");
    ui.keys(" now");
    shows(&ui, &["Round down now", "2 of 2 go along"]);

    ui.key(TAB);
    ui.click("Round down now");
    ui.keys("x ");
    shows(&ui, &["x Round down now", "2 of 2 go along"]);
}

/// The place with the keys is where the terminal and a screen reader look.
#[test]
fn only_one_place_has_the_keys() {
    let mut ui = form(Some(notes_of(2)));
    let marked = |ui: &Ui| ui.lines().iter().any(|line| line.contains("❯[x]"));
    assert!(!marked(&ui), "{}", ui.text());
    shows(&ui, &["Tab Next", "Ctrl+e Editor"]);
    assert!(is_in_text(&ui));
    ui.key(KeyCode::BackTab);
    assert!(marked(&ui), "{}", ui.text());
    assert!(!is_in_text(&ui));
    ui.key(KeyCode::Down);
    assert!(read(&ui).contains("Note 2"), "{}", read(&ui));
    ui.key(KeyCode::Up);
    shows(&ui, &["Space Leave out", "Tab Next"]);
    ui.keys(" ");
    shows(&ui, &["Space Take along"]);
    ui.click("Take along");
    shows(&ui, &["2 of 2 go along"]);
}

/// Somebody has pushed since the page was drawn.
#[test]
fn the_changes_know_the_newest_commit() {
    let (mut ui, _) = form_and_next(Some(notes_of(1)));
    let old = ReviewDraft {
        head: Sha("0ld".into()),
        ..draft(vec![note(1, "Rename it")], vec![])
    };
    drop(ui.key(ESC));
    let effects = ui.keys("C");
    let next = has_notes(&mut ui, &effects, Some(old));
    let mut looks = next.iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::Look { ask, .. }) => Some(*ask),
        _ => None,
    });
    let ask = looks.next().expect("a question about the changes");
    let newer = Sha("newer".into());
    let changes = Changes {
        head: newer.clone(),
        ..new_changes()
    };
    let answer = Ok(Box::new(Content::Changes(changes)));
    let at = Subject::Changes(pr_id(NUMBER));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    shows(&ui, &["1 of 1 go along", "[x] src/pay.rs:41"]);
    let UserWish::SendNotes { notes, .. } = sent(&ui.ctrl('s')) else {
        panic!("no notes");
    };
    assert_eq!(notes[0].commit, Some(newer));
}

/// Another window can have sent all of them. Then the text has the keys again.
#[test]
fn a_list_that_is_empty_by_now_gives_the_keys_back() {
    for left in [None, Some(notes_of(1))] {
        let mut ui = form(Some(notes_of(3)));
        ui.keys("Go");
        ui.key(KeyCode::BackTab);
        for _ in 0..3 {
            ui.key(KeyCode::Down);
        }
        let (id, _) = asked_once(&ui.ctrl('s'));
        let refused = ActionOutcome::Failed("Your notes have changed since.".into());
        ui.app.on_message(outcome(id, refused));
        let effects = ui.ctrl('s');
        let is_empty = left.is_none();
        has_notes(&mut ui, &effects, left);
        ui.keys(" ");
        if is_empty {
            ui.keys("on");
            shows(&ui, &["Go on"]);
        } else {
            shows(&ui, &["0 of 1 go along"]);
        }
    }
}

#[test]
fn a_text_with_notes_is_not_longer_than_one_without() {
    let mut ui = form(Some(notes_of(1)));
    ui.app.on_paste(&"x".repeat(10_001));
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    shows(&ui, &["An answer has at most 10,000 characters."]);
}

/// A long question, the notes and the text share a small window.
#[test]
fn a_question_leaves_room_for_the_notes_and_the_text() {
    let s = one(|work| {
        work.pr = Some(pr_id(NUMBER));
        work.hold = Some(push_failed(&"word ".repeat(300)));
        work.since = ago(9);
    });
    let mut ui = open_work(s, red_page());
    ui.size = (80, 24);
    let effects = ui.keys("C");
    has_notes(&mut ui, &effects, Some(notes_of(9)));
    ui.keys("Round down");
    shows(
        &ui,
        &[
            "Note 1",
            "Note 4",
            "Round down",
            "PgDn Read on",
            "Esc Cancel",
        ],
    );
}

/// Two rows that look the same would be a yes to something unseen.
#[test]
fn a_long_path_leaves_the_line_the_doubt_and_the_note_visible() {
    let long = |id, body: &str| LineRemark {
        path: "services/payments/src/main/java/com/example/payments/checkout/CardService.java"
            .into(),
        ..note(id, body)
    };
    let notes = vec![long(1, "Rename it")];
    let ui = form(Some(draft(notes, vec![long(2, &"Why so? ".repeat(20))])));
    shows(
        &ui,
        &[
            "/checkout/CardService.java:11 Rename it",
            "Service.java:12 (the code has changed) Why so? Why so?",
        ],
    );
}

pub fn refused_once(ui: &mut Ui) -> Vec<Effect> {
    let (id, _) = asked_once(&ui.ctrl('s'));
    let refused = ActionOutcome::Failed("No.".into());
    ui.app.on_message(outcome(id, refused));
    ui.ctrl('s')
}

pub fn now_asks(ui: &mut Ui, change: impl FnOnce(&mut WorkView)) {
    let other = one(|work| {
        work.pr = Some(pr_id(NUMBER));
        work.hold = Some(push_failed("rejected"));
        work.since = ago(1);
        change(work);
    });
    ui.app.on_message(ToUi::Snapshot(Box::new(other)));
}

/// It comes while the notes are read again.
#[test]
fn another_question_is_not_called_a_change_of_the_notes() {
    for (count, says) in [
        (
            1,
            "The question is another one now. Read it, then send your answer again.",
        ),
        (
            2,
            "The question and your notes have changed. Look at both, then send it again.",
        ),
    ] {
        let mut ui = form(Some(notes_of(1)));
        ui.keys("Yes");
        let effects = refused_once(&mut ui);
        now_asks(&mut ui, |_| {});
        let next = has_notes(&mut ui, &effects, Some(notes_of(count)));
        assert_eq!(asked_for(&next), []);
        shows(&ui, &[says, "Yes"]);
        assert!(!ui.shows("Your notes have"), "{}", ui.text());
        let request = asked_once(&ui.ctrl('s')).1;
        assert!(matches!(request, WorkRequest::Tell { seen, .. } if seen == ago(1)));
    }
}

#[test]
fn a_text_that_was_changed_meanwhile_is_named_as_such() {
    let mut ui = form(Some(notes_of(1)));
    ui.keys("Yes");
    let effects = refused_once(&mut ui);
    ui.keys(" but");
    let next = has_notes(&mut ui, &effects, Some(notes_of(1)));
    assert_eq!(asked_for(&next), []);
    shows(&ui, &["Yes but", "Your text has changed meanwhile."]);
    let here = vec![as_sent(note(1, "Note 1"), Some(head()), false)];
    assert_eq!(sent(&ui.ctrl('s')), wish("Yes but", here));
}

/// The user has the folder for a while, and then the work takes an answer again.
#[test]
fn a_form_that_was_closed_while_it_read_the_notes_opens_again() {
    let mut ui = form(Some(notes_of(1)));
    ui.keys("Yes");
    let effects = refused_once(&mut ui);
    now_asks(&mut ui, |work| work.hold = Some(Hold::TakenOver));
    has_notes(&mut ui, &effects, Some(notes_of(2)));
    shows(&ui, &["It takes no answer now."]);
    now_asks(&mut ui, |work| work.since = ago(0));
    shows(&ui, &["The question is another one now."]);
    let request = asked_once(&ui.ctrl('s')).1;
    assert!(matches!(request, WorkRequest::Tell { seen, .. } if seen == ago(0)));
}
