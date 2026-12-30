//! Notes on a work folder go to its agent before there is a pull request.

use cruisectl::domain::folder_changes::{FolderChanges, FolderOwner};
use cruisectl::domain::work::Noted;
use cruisectl::domain::*;
use cruisectl::protocol::{DraftRequest, Input, ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use cruisectl::ui::keymap::KeyMap;
use uuid::Uuid;

use super::detail_support::*;
use super::folder_notes::{draft, found, known, note, older};
use super::support::*;
use super::telling_sessions::{MARKS, page, page_with, terminal_shows, working};
use super::terminal_support::ID;
use super::works_support::{draft_ask, has_notes};

/// Its story has no pull request.
fn alone() -> Snapshot {
    let mut s = working();
    for pr in &mut s.prs {
        pr.story = pr.story.take().filter(|key| key.0 != "PAY-151");
    }
    s
}

fn noted(draft: ReviewDraft) -> Snapshot {
    Snapshot {
        reviews: vec![draft],
        ..alone()
    }
}

/// Tells the form what is in the folder. Returns what the app does next.
fn has_files(ui: &mut Ui, found: Option<FolderChanges>) -> Vec<Effect> {
    let (ask, at) = ui.looks_for(now()).expect("a look");
    assert_eq!(at, Subject::FolderChanges(FolderOwner::Session(ID)));
    let answer = Ok(Box::new(Content::FolderChanges(found.map(Box::new))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.buffer();
    ui.app.on_tick(now())
}

fn form(notes: ReviewDraft) -> Ui {
    form_with(KeyMap::default(), "C", notes)
}

/// `answer` is the key that opens it.
fn form_with(keymap: KeyMap, answer: &str, notes: ReviewDraft) -> Ui {
    let mut ui = page_with(keymap, noted(notes.clone()));
    ui.keys(answer);
    let effects = has_files(&mut ui, Some(found()));
    assert_eq!(draft_ask(&effects).1, DraftRequest::Read(notes.of.clone()));
    has_notes(&mut ui, &effects, Some(notes));
    ui
}

#[test]
fn the_agent_gets_notes_on_its_files_before_there_is_a_pull_request() {
    let mut ui = form(draft(vec![known("Why public?")]));
    insta::assert_snapshot!(ui.text());
    assert_eq!(ui.ctrl('s'), []);
    terminal_shows(&mut ui, MARKS);

    let effects = ui.keys("y");
    let text = effects.iter().find_map(|effect| match effect {
        Effect::Send(ToEngine::Input {
            input: Input::Paste { text, .. },
            ..
        }) => Some(text.clone()),
        _ => None,
    });
    let text = text.expect("a paste");
    let line = note("").line;
    let place = format!("1. src/http/limit.rs:{line}\n");
    assert!(text.contains(&place), "no commit has these files: {text}");
    match draft_ask(&effects).1 {
        DraftRequest::Give { of, session, notes } => {
            assert_eq!((of, session), (draft(Vec::new()).of, ID));
            assert_eq!(notes[0].note, known("Why public?"));
        }
        other => panic!("{other:?}"),
    }
}

/// So they fit, although the agent has gone on since.
#[test]
fn older_notes_find_their_lines_before_they_go() {
    let ui = form(older(vec![known("Why public?")]));
    assert!(ui.shows("Why public?"), "{}", ui.text());
    assert!(!ui.shows("the code may have changed"), "{}", ui.text());
}

#[test]
fn without_its_folder_an_agent_gets_nothing() {
    let mut ui = page(noted(draft(vec![known("Why public?")])));
    ui.keys("C");
    let effects = has_files(&mut ui, None);
    assert_eq!(effects, []);
    assert!(
        ui.shows("Its work folder isn't there any more"),
        "{}",
        ui.text()
    );
    assert_eq!(ui.ctrl('s'), []);
    assert!(
        ui.shows("Its work folder isn't there any more"),
        "{}",
        ui.text()
    );

    // It was only away for a while, such as on a disk that wasn't mounted.
    let later = now() + jiff::SignedDuration::from_secs(60);
    let (ask, at) = ui.looks_for(later).expect("another look");
    let answer = Ok(Box::new(Content::FolderChanges(Some(Box::new(found())))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    let effects = ui.app.on_tick(later);
    has_notes(&mut ui, &effects, Some(draft(vec![known("Why public?")])));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    assert!(!ui.shows("isn't there any more"), "{}", ui.text());
}

#[test]
fn once_its_folder_is_gone_so_is_the_last_row() {
    let mut ui = form(draft(vec![known("Why public?")]));
    ui.key(TAB);
    assert!(ui.shows("❯ Show the message"), "{}", ui.text());

    let later = now() + jiff::SignedDuration::from_secs(60);
    let (ask, at) = ui.looks_for(later).expect("another look");
    let answer = Ok(Box::new(Content::FolderChanges(None)));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    let before = ui.text();
    assert!(!ui.shows("Show the message"), "{before}");
    ui.key(TAB);
    assert_eq!(ui.text(), before);
    // The notes have the keys again.
    ui.keys(" ");
    assert_ne!(ui.text(), before);
}

#[test]
fn a_folder_that_cannot_be_read_says_why() {
    let mut ui = page(noted(draft(vec![known("Why public?")])));
    ui.keys("C");
    let (ask, at) = ui.looks_for(now()).expect("a look");
    let answer = Err("The work folder can't be read.".into());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(ui.shows("The work folder can't be read."), "{}", ui.text());
    assert!(!ui.shows("You have no notes"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
}

/// The notes of one branch aren't about the files of another.
#[test]
fn another_branch_has_its_own_notes() {
    let mut ui = form(draft(vec![known("Why public?")]));
    let later = now() + jiff::SignedDuration::from_secs(60);
    let other = FolderChanges {
        branch: "main-2".into(),
        ..found()
    };
    let (ask, at) = ui.looks_for(later).expect("another look");
    let of = NotesOf::Folder(other.noted_branch());
    let answer = Ok(Box::new(Content::FolderChanges(Some(Box::new(other)))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(!ui.shows("Why public?"), "{}", ui.text());
    let effects = ui.app.on_tick(later);
    assert_eq!(draft_ask(&effects).1, DraftRequest::Read(of));
    has_notes(&mut ui, &effects, None);
    let why = "You have no notes on the branch that this agent is on now.";
    assert!(ui.shows(why), "{}", ui.text());
}

#[test]
fn the_key_is_offered_once_there_are_notes_on_files_of_the_repo() {
    assert!(!hints(&page(alone())).contains("Give notes"));
    let mine = draft(vec![known("Why public?")]);
    assert!(hints(&page(noted(mine.clone()))).contains("Give notes"));
    let elsewhere = NotedBranch::new("shop/web", found().noted_branch().branch());
    let of = NotesOf::Folder(elsewhere);
    let ui = page(noted(ReviewDraft { of, ..mine }));
    assert!(!hints(&ui).contains("Give notes"), "{}", ui.text());
}

fn paste_of(effects: &[Effect]) -> Option<&str> {
    effects.iter().find_map(|effect| match effect {
        Effect::Send(ToEngine::Input {
            input: Input::Paste { text, .. },
            ..
        }) => Some(&**text),
        _ => None,
    })
}

/// These notes after the agent got them.
fn given(mut mine: ReviewDraft, minutes: i64) -> ReviewDraft {
    let notes = mine.lines.iter().chain(&mine.lost).chain(
        // One that it got before can go along again.
        mine.given.iter().map(|given| &given.note),
    );
    let notes: Vec<Noted> = notes
        .map(|note| Noted {
            note: note.clone(),
            commit: Some(mine.head.clone()),
            may_not_fit: false,
            is_wanted: false,
        })
        .collect();
    mine.at = ago(minutes);
    mine.with_given(&notes, ID, ago(minutes))
}

/// The question stands in two windows, or the note changes while it does.
#[test]
fn notes_that_changed_since_the_question_are_not_given() {
    let mine = draft(vec![known("Why public?")]);
    let before = given(mine.clone(), 9);
    let deleted = draft(Vec::new());
    let changed = draft(vec![known("Why not?")]);
    let other = LineRemark {
        id: Uuid::from_u128(8),
        ..known("Also this.")
    };
    let two = draft(vec![known("Why public?"), other]);
    for (now, later) in [
        // One of two that is still there isn't enough.
        (&two, &mine),
        (&mine, &given(mine.clone(), 0)),
        (&mine, &deleted),
        (&mine, &changed),
        (&before, &given(before.clone(), 0)),
        (&before, &deleted),
    ] {
        for is_changed in [false, true] {
            let mut ui = form(now.clone());
            if !now.given.is_empty() {
                ui.keys(" ");
            }
            ui.ctrl('s');
            terminal_shows(&mut ui, MARKS);
            if is_changed {
                show(&mut ui, noted(later.clone()));
            }
            let effects = ui.keys("y");
            assert_eq!(paste_of(&effects).is_none(), is_changed, "{later:?}");
            let says = ui.shows("changed or given in another window");
            assert_eq!(says, is_changed, "{}", ui.text());
        }
    }
}

/// The notes move there with their folder, and stay the same.
#[test]
fn notes_can_be_given_if_a_pull_request_opens_during_the_question() {
    let mine = draft(vec![known("Why public?")]);
    let mut ui = form(mine.clone());
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    let of = pr_id(900).into();
    show(&mut ui, noted(ReviewDraft { of, ..mine }));
    assert!(paste_of(&ui.keys("y")).is_some(), "{}", ui.text());
}

/// The notes were written there, so nobody has to look for the agent first.
#[test]
fn the_key_works_beside_the_changes_too() {
    let mine = draft(vec![known("Why public?")]);
    let mut ui = page(noted(mine.clone()));
    ui.keys("4");
    has_files(&mut ui, Some(found()));
    ui.right_click("Why public?");
    assert!(ui.shows("Give notes (C)"), "{}", ui.text());
    ui.key(ESC);
    ui.keys("C");
    assert!(
        ui.shows("Give claude your notes on PAY-151"),
        "{}",
        ui.text()
    );
    let effects = has_files(&mut ui, Some(found()));
    assert_eq!(draft_ask(&effects).1, DraftRequest::Read(mine.of));
}

#[test]
fn a_note_fits_again_once_its_line_is_back() {
    let mut ui = form(draft(vec![known("Why public?")]));
    for (seconds, is_there) in [(60, false), (120, true)] {
        let mut now_there = found();
        if !is_there {
            now_there.changes.head = Sha::of_files("aa01");
            let files = &mut now_there.changes.files;
            files.retain(|file| file.path != note("").path);
        }
        let later = now() + jiff::SignedDuration::from_secs(seconds);
        let (ask, at) = ui.looks_for(later).expect("another look");
        let answer = Ok(Box::new(Content::FolderChanges(Some(Box::new(now_there)))));
        ui.app.on_message(ToUi::Look { ask, at, answer });
        assert_eq!(ui.shows("1 of 1 go along"), is_there, "{}", ui.text());
    }
}

/// Its text is all that there is of it, so it goes only where the user sees it whole.
#[test]
fn a_note_that_no_agent_has_is_deleted_in_the_changes() {
    let mut ui = form(draft(vec![known("Why public?")]));
    assert_eq!(ui.keys("x"), []);
    assert!(ui.shows("go to it in the Changes tab"), "{}", ui.text());
    let mut ui = form(given(draft(vec![known("Why public?")]), 9));
    let request = draft_ask(&ui.keys("x")).1;
    assert!(
        matches!(request, DraftRequest::Forget { .. }),
        "{request:?}"
    );
}

/// `None` is an action without a key.
fn own_keys(answer: &str, comment: Option<&str>) -> KeyMap {
    let comment = comment.map(ToString::to_string).into_iter().collect();
    let own = [
        ("answer".to_string(), vec![answer.to_string()]),
        ("comment".to_string(), comment),
    ];
    KeyMap::with(&own.into()).expect("valid keys")
}

#[test]
fn deleting_a_note_in_the_changes_names_your_own_key() {
    for (comment, says) in [
        (Some("I"), "go to it in the Changes tab. Press I there."),
        (None, "go to it in the Changes tab."),
    ] {
        let notes = draft(vec![known("Why public?")]);
        let mut ui = form_with(own_keys("Z", comment), "Z", notes);
        ui.keys("x");
        assert!(ui.shows(says), "{}", ui.text());
        assert_eq!(ui.shows("Press"), comment.is_some(), "{}", ui.text());
    }
}

#[test]
fn notes_that_changed_name_your_own_key_to_see_them() {
    let notes = draft(vec![known("Why public?")]);
    let mut ui = form_with(own_keys("Z", Some("I")), "Z", notes);
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    show(&mut ui, noted(draft(Vec::new())));
    ui.keys("y");
    assert!(ui.shows("Look at them again with Z."), "{}", ui.text());
}

#[test]
fn letters_move_in_the_list_as_arrows_do() {
    let other = LineRemark {
        id: uuid::Uuid::from_u128(10),
        line: 4,
        body: "Why this size?".into(),
        ..known("")
    };
    let mut ui = form(draft(vec![known("Why public?"), other]));
    for (key, text) in [
        ("j", "Why this size?"),
        ("j", "Why this size?"),
        ("k", "Why public?"),
    ] {
        ui.keys(key);
        let mut rows = ui.lines().into_iter();
        let marked = rows.find(|row| row.contains('❯')).unwrap_or_default();
        assert!(marked.contains(text), "{key}: {}", ui.text());
    }
}
