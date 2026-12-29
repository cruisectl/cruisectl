//! Notes on a work folder go to its agent before there is a pull request.

use cruisectl::domain::folder_changes::{FolderChanges, FolderOwner};
use cruisectl::domain::*;
use cruisectl::protocol::{DraftRequest, Input, ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::folder_notes::{draft, found, known, note, older};
use super::support::*;
use super::telling_sessions::{MARKS, page, terminal_shows, working};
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
    let mut ui = page(noted(notes.clone()));
    ui.keys("C");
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
fn a_folder_that_cannot_be_read_says_why() {
    let mut ui = page(noted(draft(vec![known("Why public?")])));
    ui.keys("C");
    let (ask, at) = ui.looks_for(now()).expect("a look");
    let answer = Err("The work folder can't be read.".into());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(ui.shows("The work folder can't be read."), "{}", ui.text());
    assert!(!ui.shows("You have no notes here"), "{}", ui.text());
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
    assert!(ui.shows("You have no notes here"), "{}", ui.text());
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
