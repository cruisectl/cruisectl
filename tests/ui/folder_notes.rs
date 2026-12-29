//! Notes on what an agent has changed in its work folder, before there is a pull request.

use crossterm::event::KeyCode;
use cruisectl::domain::folder_changes::{FolderChanges, FolderOwner};
use cruisectl::domain::*;
use cruisectl::protocol::{DraftRequest, ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use jiff::SignedDuration;
use uuid::Uuid;

use super::detail_support::*;
use super::reviewing::{answers, asks};
use super::support::*;

const NEW: &str = "src/http/limit.rs";
/// Only in the new file.
const INSIDE: &str = "pub struct RateLimit";
const GONE: &str = "These lines have changed since you looked.";
const NO_FOLDER: &str = "The work folder is gone or on another branch now.";

fn at() -> Subject {
    Subject::FolderChanges(FolderOwner::Session(Uuid::from_u128(151)))
}

pub fn found() -> FolderChanges {
    match look_in_demo(&at()) {
        Ok(Content::FolderChanges(Some(found))) => *found,
        other => panic!("{other:?}"),
    }
}

fn branch() -> NotesOf {
    NotesOf::Folder(found().noted_branch())
}

fn file() -> FileChange {
    let files = found().changes.files.into_iter();
    let mut files = files.filter(|file| file.path == NEW);
    files.next().expect("the new file")
}

/// On the line that the tests click on, as the form makes it.
pub fn note(body: &str) -> LineRemark {
    let file = file();
    let ChangeBody::Rows(hunks) = &file.body else {
        panic!("no lines");
    };
    let mut rows = hunks.iter().flat_map(|hunk| &hunk.lines);
    let row = rows.find(|row| row.code().0.contains(INSIDE));
    let note = LineRemark::about(NEW, &[row.expect("the line")], body).expect("a line");
    note.within(&file)
}

/// As the engine keeps it.
pub fn known(body: &str) -> LineRemark {
    LineRemark {
        id: Uuid::from_u128(7),
        ..note(body)
    }
}

pub fn draft(lines: Vec<LineRemark>) -> ReviewDraft {
    ReviewDraft {
        of: branch(),
        head: found().changes.head,
        verdict: None,
        body: String::new(),
        lines,
        lost: Vec::new(),
        given: Vec::new(),
        folder: None,
        at: now(),
    }
}

/// Written before the agent changed its files again.
pub fn older(lines: Vec<LineRemark>) -> ReviewDraft {
    ReviewDraft {
        head: Sha::of_files("0d1e"),
        ..draft(lines)
    }
}

fn changes(s: Snapshot) -> Ui {
    let mut ui = tab(s, story(151), "4");
    ui.size = (100, 45);
    ui.click(INSIDE);
    ui
}

/// The form for a note on that line, with these notes on the computer.
fn form(notes: Option<ReviewDraft>) -> (Ui, Vec<Effect>) {
    let mut ui = changes(snapshot());
    let effects = ui.keys("c");
    let (ask, request) = asks(&effects);
    assert_eq!(request, DraftRequest::Read(branch()));
    let effects = answers(&mut ui, ask, notes);
    (ui, effects)
}

/// What the form wants to look at.
fn looks(effects: &[Effect]) -> u64 {
    let mut looks = effects.iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::Look { ask, at: about, .. }) if *about == at() => Some(*ask),
        _ => None,
    });
    let ask = looks.next();
    ask.unwrap_or_else(|| panic!("no look: {effects:?}"))
}

fn tell(ui: &mut Ui, ask: u64, found: Option<FolderChanges>) {
    let answer = Ok(Box::new(Content::FolderChanges(found.map(Box::new))));
    let at = at();
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.buffer();
}

/// The agent has put lines above all others in the new file.
fn with_lines_above(count: u32) -> FolderChanges {
    let mut found = found();
    found.changes.head = Sha::of_files(&format!("9f8e{count}"));
    for file in &mut found.changes.files {
        if let (NEW, ChangeBody::Rows(hunks)) = (file.path.as_str(), &mut file.body) {
            for row in hunks.iter_mut().flat_map(|hunk| &mut hunk.lines) {
                row.new = row.new.map(|line| line + count);
            }
        }
    }
    found
}

fn saved(effects: &[Effect]) -> (u64, DraftRequest) {
    let (ask, request) = asks(effects);
    assert!(matches!(request, DraftRequest::Note { .. }), "{request:?}");
    (ask, request)
}

#[test]
fn a_note_on_a_work_folder_stays_on_this_computer() {
    let (mut ui, _) = form(None);
    insta::assert_snapshot!(ui.text());
    ui.keys("Why public?");
    let (ask, request) = saved(&ui.ctrl('s'));
    assert_eq!(
        request,
        DraftRequest::Note {
            of: branch(),
            head: found().changes.head,
            was: None,
            now: Some(Box::new(note("Why public?"))),
        }
    );
    answers(&mut ui, ask, Some(draft(vec![known("Why public?")])));
    assert!(!ui.shows("Note on"), "{}", ui.text());
}

#[test]
fn notes_stand_below_the_lines_of_the_folder() {
    let mut ui = changes(snapshot());
    assert!(!ui.shows("Why public?"), "{}", ui.text());

    // Also those that come while the page is open.
    let gone = LineRemark {
        path: "src/gone.rs".into(),
        ..note("This one is lost.")
    };
    let mine = ReviewDraft {
        lost: vec![gone],
        ..draft(vec![known("Why public?")])
    };
    show(&mut ui, with(|s| s.reviews.push(mine.clone())));
    insta::assert_snapshot!(ui.text());

    let other = NotedBranch::new(&found().repo, "main-2");
    let other = ReviewDraft {
        of: NotesOf::Folder(other),
        ..mine
    };
    let ui = changes(with(|s| s.reviews.push(other)));
    assert!(!ui.shows("Why public?"), "{}", ui.text());
    assert!(!ui.shows("This one is lost."), "{}", ui.text());
}

#[test]
fn a_note_stays_at_its_line_while_the_agent_goes_on() {
    let before = LineRemark {
        line: 1,
        ..known("Why public?")
    };
    let mine = older(vec![before]);
    let ui = changes(with(|s| s.reviews.push(mine)));
    let all = ui.text();
    let row = |text: &str| all.lines().position(|line| line.contains(text));
    let line = row(INSIDE).expect("the line");
    assert_eq!(row("Why public?"), Some(line + 1), "{all}");
    assert!(!ui.shows("no line here any more"), "{all}");
}

#[test]
fn a_note_can_be_changed_and_deleted() {
    let mine = || Some(draft(vec![known("Why public?")]));
    let (mut ui, _) = form(mine());
    assert!(ui.shows("Why public?"), "{}", ui.text());
    ui.keys(" And why here?");
    let (_, request) = saved(&ui.ctrl('s'));
    let DraftRequest::Note { was, now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(was, Some(Box::new(known("Why public?"))));
    assert_eq!(now.expect("a note").body, "Why public? And why here?");

    let (mut ui, _) = form(mine());
    let (_, request) = saved(&ui.ctrl('x'));
    let DraftRequest::Note { was, now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!((was, now), (Some(Box::new(known("Why public?"))), None));
}

/// The other notes are about older files, so the form has to look again. By then, the agent
/// can have gone on once more.
#[test]
fn a_new_note_goes_along_with_its_line_if_the_agent_goes_on() {
    let other = LineRemark {
        id: Uuid::from_u128(8),
        ..known("Older.")
    };
    let was = older(vec![other]);
    let (mut ui, effects) = form(Some(was.clone()));
    ui.keys("Newer.");
    ui.ctrl('s');
    assert!(ui.shows("Wait until your notes are here."), "{}", ui.text());

    let now = with_lines_above(3);
    tell(&mut ui, looks(&effects), Some(now.clone()));
    let moved = was.clone().moved_to(&now.changes);
    assert_eq!(moved.lines[0].line, note("").line + 3);

    let (ask, request) = asks(&ui.ctrl('s'));
    let both = (Box::new(was), Box::new(moved.clone()));
    assert_eq!(
        request,
        DraftRequest::Move {
            was: both.0,
            now: both.1
        }
    );
    let (_, request) = saved(&answers(&mut ui, ask, Some(moved.clone())));
    let DraftRequest::Note {
        head,
        was,
        now: new,
        ..
    } = request
    else {
        panic!("{request:?}");
    };
    assert_eq!(head, now.changes.head);
    assert_eq!(was.as_deref(), Some(&moved.lines[0]));
    let new = new.expect("a note");
    assert_eq!((new.line, new.body.as_str()), (note("").line + 3, "Newer."));
}

/// The form looks again and again. What is on its way to the engine must stay as it was sent.
#[test]
fn a_look_in_between_changes_nothing_that_is_on_its_way() {
    let later = |seconds| now() + SignedDuration::from_secs(seconds);
    let look = |ui: &mut Ui, seconds| ui.looks_for(later(seconds)).expect("a look").0;
    let was = older(vec![known("Older.")]);
    let (mut ui, effects) = form(Some(was.clone()));
    ui.keys("Newer.");
    tell(&mut ui, looks(&effects), Some(with_lines_above(3)));
    let ask = look(&mut ui, 60);
    tell(&mut ui, ask, Some(with_lines_above(5)));

    // From where it was in the beginning.
    let now = with_lines_above(5).changes;
    let moved = was.clone().moved_to(&now);
    let (ask, request) = asks(&ui.ctrl('s'));
    let both = (Box::new(was), Box::new(moved.clone()));
    let (was, new) = both;
    assert_eq!(request, DraftRequest::Move { was, now: new });

    let other = look(&mut ui, 120);
    tell(&mut ui, other, Some(with_lines_above(7)));
    let (_, request) = saved(&answers(&mut ui, ask, Some(moved.clone())));
    let DraftRequest::Note {
        head,
        was,
        now: new,
        ..
    } = request
    else {
        panic!("{request:?}");
    };
    assert_eq!(head, now.head);
    assert_eq!(was.as_deref(), Some(&moved.lines[0]));
    assert_eq!(new.expect("a note").line, note("").line + 5);
}

#[test]
fn a_look_after_the_note_is_saved_does_not_keep_the_form_open() {
    let was = older(vec![known("Older.")]);
    let (mut ui, effects) = form(Some(was.clone()));
    ui.keys("Newer.");
    tell(&mut ui, looks(&effects), Some(with_lines_above(3)));
    let moved = was.moved_to(&with_lines_above(3).changes);
    let (ask, _) = asks(&ui.ctrl('s'));
    let (ask, _) = saved(&answers(&mut ui, ask, Some(moved.clone())));

    let later = now() + SignedDuration::from_secs(60);
    let look = ui.looks_for(later).expect("a look").0;
    let answer = Ok(Some(Box::new(moved)));
    ui.app.on_message(ToUi::Draft { ask, answer });
    tell(&mut ui, look, Some(with_lines_above(3)));
    assert!(ui.shows("Ctrl+s Save"), "{}", ui.text());
    ui.app.on_tick(later);
    assert!(!ui.shows("Ctrl+s Save"), "{}", ui.text());
}

#[test]
fn a_note_whose_lines_are_gone_is_not_saved_elsewhere() {
    let (mut ui, effects) = form(Some(older(vec![known("Older.")])));
    ui.keys("Newer.");
    let ask = looks(&effects);
    let mut now = with_lines_above(3);
    now.changes.files.retain(|file| file.path != NEW);
    tell(&mut ui, ask, Some(now));
    assert!(ui.shows(GONE), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);
    assert!(ui.shows(GONE) && ui.shows("Newer."), "{}", ui.text());
}

#[test]
fn a_note_is_not_saved_for_another_branch() {
    let on_other = FolderChanges {
        branch: "main-2".into(),
        ..found()
    };
    for now in [None, Some(on_other)] {
        let (mut ui, effects) = form(Some(older(vec![known("Older.")])));
        ui.keys("Newer.");
        tell(&mut ui, looks(&effects), now);
        assert!(ui.shows(NO_FOLDER), "{}", ui.text());
        assert_eq!(ui.ctrl('s'), []);
        assert!(ui.shows("Newer."), "{}", ui.text());
    }
}

/// Texts that are kept for later belong to something on GitHub or in Jira.
#[test]
fn a_text_goes_only_after_a_yes() {
    let (mut ui, _) = form(None);
    ui.keys("Why public?");
    ui.key(KeyCode::Esc);
    assert!(ui.shows("Throw your text away?"), "{}", ui.text());
    ui.keys("n");
    assert!(
        ui.shows("Note on") && ui.shows("Why public?"),
        "{}",
        ui.text()
    );

    // One that wasn't changed is still there.
    let (mut ui, _) = form(Some(draft(vec![known("Why public?")])));
    ui.key(KeyCode::Esc);
    assert!(!ui.shows("Throw") && !ui.shows("Note on"), "{}", ui.text());
}

#[test]
fn a_right_click_has_it_too() {
    let mut ui = changes(snapshot());
    ui.right_click(INSIDE);
    let effects = ui.click("Note (c)");
    assert_eq!(asks(&effects).1, DraftRequest::Read(branch()));
}

#[test]
fn a_note_needs_a_line_of_the_folder() {
    let mut ui = tab(snapshot(), story(151), "4");
    assert_eq!(ui.keys("c"), []);
    let why = "Go to a line of code first";
    assert!(ui.bottom().contains(why), "{}", ui.text());

    let mut ui = detail(snapshot(), story(151));
    ui.keys("4");
    assert!(ui.shows("Loading"), "{}", ui.text());
    assert_eq!(ui.keys("c"), []);
    let why = "There is no code here for a note";
    assert!(ui.bottom().contains(why), "{}", ui.text());
}

/// The engine has moved the notes there, and the page doesn't know it yet.
#[test]
fn a_note_still_gets_its_place_when_a_pull_request_opens_meanwhile() {
    let there = ReviewDraft {
        of: pr_id(88).into(),
        head: Sha("4b1d90c7e2a35f6808d1c9b7e3f2a6d5c4b3a291".into()),
        ..draft(vec![known("Older.")])
    };
    let (mut ui, effects) = form(Some(there.clone()));
    let ask = looks(&effects);
    tell(&mut ui, ask, Some(found()));
    assert!(ui.shows("Older."), "{}", ui.text());
    ui.keys(" Newer.");
    let (_, request) = asks(&ui.ctrl('s'));
    let now = there.clone().moved_to(&found().changes);
    let (was, now) = (Box::new(there), Box::new(now));
    assert_eq!(request, DraftRequest::Move { was, now });
}
