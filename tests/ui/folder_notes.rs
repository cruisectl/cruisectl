//! Notes on what an agent has changed in its work folder, before there is a pull request.

use crossterm::event::KeyCode;
use cruisectl::domain::folder_changes::{FolderChanges, FolderOwner};
use cruisectl::domain::work::{
    Hold, Noted, PartState, Phase, Step, UserWish, WorkRequest, WorkView,
};
use cruisectl::domain::*;
use cruisectl::protocol::{DraftRequest, ToEngine, ToUi};
use cruisectl::ui::app::Effect;
use jiff::SignedDuration;
use uuid::Uuid;

use super::detail_support::*;
use super::reviewing::{answers, asks};
use super::support::*;
use super::works_support::{asked_once, id, one, splits};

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
    let effects = effects.into_iter();
    let effects = effects.chain(answers(&mut ui, ask, notes)).collect();
    (ui, effects)
}

/// The page with this note, and the form that opens on it.
fn form_on(mine: &ReviewDraft, text: &str) -> (Ui, Vec<Effect>) {
    let mut ui = changes(with(|s| s.reviews.push(mine.clone())));
    ui.click(text);
    let effects = ui.keys("c");
    (ui, effects)
}

/// All that the form wants, also once it has these notes.
fn answered(ui: &mut Ui, mut effects: Vec<Effect>, mine: ReviewDraft) -> Vec<Effect> {
    let (ask, _) = asks(&effects);
    effects.extend(answers(ui, ask, Some(mine)));
    effects
}

fn look_after(ui: &mut Ui, seconds: i64) -> u64 {
    let later = now() + SignedDuration::from_secs(seconds);
    let (ask, about) = ui.looks_for(later).expect("a look");
    assert_eq!(about, at());
    ask
}

/// Another text in this line of the new file.
fn with_line(mut found: FolderChanges, at: u32, text: &str) -> FolderChanges {
    found.changes.head = Sha::of_files(&format!("{} {at} {text}", found.changes.head.0));
    for file in &mut found.changes.files {
        if let (NEW, ChangeBody::Rows(hunks)) = (file.path.as_str(), &mut file.body) {
            let rows = hunks.iter_mut().flat_map(|hunk| &mut hunk.lines);
            for row in rows.filter(|row| row.new == Some(at)) {
                row.text = text.into();
            }
        }
    }
    found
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
            is_lost: false,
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
    assert!(ui.shows("Wait until the changes are here"), "{}", ui.text());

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
    // Nobody has seen the older one here, so it stays as well.
    assert_eq!(was, None);
    let new = new.expect("a note");
    assert_eq!((new.line, new.body.as_str()), (note("").line + 3, "Newer."));
}

/// The form looks again and again. What is on its way to the engine must stay as it was sent.
#[test]
fn a_look_in_between_changes_nothing_that_is_on_its_way() {
    let was = older(vec![known("Older.")]);
    let (mut ui, effects) = form(Some(was.clone()));
    ui.keys("Newer.");
    tell(&mut ui, looks(&effects), Some(with_lines_above(3)));
    let ask = look_after(&mut ui, 60);
    tell(&mut ui, ask, Some(with_lines_above(5)));

    // From where it was in the beginning.
    let now = with_lines_above(5).changes;
    let moved = was.clone().moved_to(&now);
    let (ask, request) = asks(&ui.ctrl('s'));
    let both = (Box::new(was), Box::new(moved.clone()));
    let (was, new) = both;
    assert_eq!(request, DraftRequest::Move { was, now: new });

    let other = look_after(&mut ui, 120);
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
    assert_eq!(was, None);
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
    assert!(ui.shows(GONE) && !ui.shows("Save"), "{}", ui.text());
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
        assert!(ui.shows(NO_FOLDER) && !ui.shows("Save"), "{}", ui.text());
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
    let why = "For a note on the code, go to a line first";
    assert!(ui.bottom().contains(why), "{}", ui.text());

    let mut ui = detail(snapshot(), story(151));
    ui.keys("4");
    assert!(ui.shows("Loading"), "{}", ui.text());
    assert_eq!(ui.keys("c"), []);
    let why = "The changes aren't here yet. Wait a moment.";
    assert!(ui.bottom().contains(why), "{}", ui.text());

    let answer = Err("The folder can't be read.".into());
    let ask = look_after(&mut ui, 0);
    ui.app.on_message(ToUi::Look {
        ask,
        at: at(),
        answer,
    });
    assert_eq!(ui.keys("c"), []);
    let why = "The changes couldn't be read";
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

/// The agent works on, so the page can be behind by then.
#[test]
fn the_first_note_also_looks_where_its_line_is() {
    let (mut ui, effects) = form(None);
    ui.keys("Why public?");
    tell(&mut ui, looks(&effects), Some(with_lines_above(3)));
    let (_, request) = saved(&ui.ctrl('s'));
    let DraftRequest::Note { head, now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(head, with_lines_above(3).changes.head);
    assert_eq!(now.expect("a note").line, note("").line + 3);

    // And again, for as long as somebody writes.
    let (mut ui, effects) = form(None);
    ui.keys("Why public?");
    tell(&mut ui, looks(&effects), Some(found()));
    let ask = look_after(&mut ui, 60);
    let line = note("").line;
    tell(
        &mut ui,
        ask,
        Some(with_line(found(), line, "struct Limit {")),
    );
    assert!(ui.shows(GONE) && !ui.shows("Save"), "{}", ui.text());
    assert_eq!(ui.ctrl('s'), []);

    // The agent has taken it back.
    let ask = look_after(&mut ui, 120);
    tell(&mut ui, ask, Some(found()));
    assert!(!ui.shows(GONE) && ui.shows("Save"), "{}", ui.text());
    let (_, request) = saved(&ui.ctrl('s'));
    let DraftRequest::Note { now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(now, Some(Box::new(note("Why public?"))));
}

/// Another window was faster with a note about newer files.
#[test]
fn after_a_refusal_the_form_finds_its_line_again() {
    let (mut ui, effects) = form(None);
    tell(&mut ui, looks(&effects), Some(found()));
    ui.keys("Why public?");
    let (ask, _) = saved(&ui.ctrl('s'));
    let answer = Err("The files have changed since you looked.".into());
    ui.app.on_message(ToUi::Draft { ask, answer });
    ui.buffer();
    let (ask, request) = asks(&ui.app.on_tick(now()));
    assert_eq!(request, DraftRequest::Read(branch()));

    let now = with_lines_above(3);
    let other = LineRemark {
        line: 1,
        ..known("Another.")
    };
    let other = ReviewDraft {
        head: now.changes.head.clone(),
        ..draft(vec![other])
    };
    let effects = answers(&mut ui, ask, Some(other));
    assert!(ui.shows("Why public?"), "{}", ui.text());
    // It looks at once, and says what it waits for.
    let ask = effects
        .iter()
        .chain(&ui.app.on_tick(super::support::now()))
        .find_map(|effect| match effect {
            Effect::Send(ToEngine::Look { ask, at: about, .. }) if *about == at() => Some(*ask),
            _ => None,
        });
    let ask = ask.expect("a look");
    assert_eq!(ui.ctrl('s'), []);
    assert!(ui.shows("Wait until the changes are here"), "{}", ui.text());
    tell(&mut ui, ask, Some(now.clone()));
    let effects = ui.ctrl('s');
    let (ask, request) = asks(&effects);
    let request = match request {
        DraftRequest::Move { now, .. } => saved(&answers(&mut ui, ask, Some(*now))).1,
        request => request,
    };
    let DraftRequest::Note { head, now: new, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(head, now.changes.head);
    assert_eq!(new.expect("a note").line, note("").line + 3);
}

/// Whoever types at once has to see what would be replaced.
#[test]
fn a_note_on_the_page_is_in_the_form_at_once() {
    let mine = older(vec![known("Older.")]);
    let (mut ui, effects) = form_on(&mine, "Your note: Older.");
    assert!(
        ui.shows("Older.") && ui.shows("Ctrl+x Delete"),
        "{}",
        ui.text()
    );
    ui.keys(" Newer.");
    let effects = answered(&mut ui, effects, mine);
    tell(&mut ui, looks(&effects), Some(found()));
    let (ask, request) = asks(&ui.ctrl('s'));
    let DraftRequest::Move { now, .. } = request else {
        panic!("{request:?}");
    };
    let (_, request) = saved(&answers(&mut ui, ask, Some(*now)));
    let DraftRequest::Note { was, now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(was.expect("the older one").id, known("").id);
    assert_eq!(now.expect("a note").body, "Older. Newer.");
}

/// First the line above changes, then the one below. Each time, the other one tells where the
/// line is. From how it was written, nobody can tell any more.
#[test]
fn the_form_keeps_its_note_while_the_lines_around_it_change() {
    let line = note("").line;
    let one = with_line(found(), line - 1, "// Other words about it.");
    let two = with_line(one.clone(), line + 1, "    each_minute: u32,");
    let mine = draft(vec![known("Older.")]);
    assert_eq!(mine.clone().moved_to(&one.changes).lines.len(), 1);
    assert_eq!(mine.clone().moved_to(&two.changes).lines.len(), 0);

    let (mut ui, effects) = form_on(&mine, "Your note: Older.");
    let effects = answered(&mut ui, effects, mine);
    ui.keys(" And more.");
    tell(&mut ui, looks(&effects), Some(one));
    let ask = look_after(&mut ui, 60);
    tell(&mut ui, ask, Some(two));
    assert!(ui.shows("Ctrl+x Delete"), "{}", ui.text());
    assert!(
        ui.shows("Its lines aren't in the changes any more."),
        "{}",
        ui.text()
    );

    let (ask, request) = asks(&ui.ctrl('s'));
    let DraftRequest::Move { now, .. } = request else {
        panic!("{request:?}");
    };
    let (_, request) = saved(&answers(&mut ui, ask, Some(*now)));
    let DraftRequest::Note { was, now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(was, Some(Box::new(known("Older."))));
    assert_eq!(now.expect("a note").body, "Older. And more.");
}

/// The place where a note was written counts, not the one where it was last.
#[test]
fn a_note_is_back_at_its_line_while_the_form_is_open() {
    let mine = draft(vec![known("Older.")]);
    let (mut ui, effects) = form_on(&mine, "Your note: Older.");
    let effects = answered(&mut ui, effects, mine);
    let line = note("").line;
    let without = with_line(found(), line, "struct Limit {");
    tell(&mut ui, looks(&effects), Some(without));
    assert!(ui.shows("Its lines aren't in"), "{}", ui.text());
    let ask = look_after(&mut ui, 60);
    tell(&mut ui, ask, Some(found()));
    assert!(!ui.shows("Its lines aren't in"), "{}", ui.text());

    // Nothing has moved, so there is nothing to tell the engine before that.
    ui.keys(" Newer.");
    let (_, request) = saved(&ui.ctrl('s'));
    let DraftRequest::Note { head, was, now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(head, found().changes.head);
    assert_eq!(was, Some(Box::new(known("Older."))));
    assert_eq!(now, Some(Box::new(note("Older. Newer."))));
}

#[test]
fn a_note_without_a_line_can_be_changed_and_deleted() {
    let gone = LineRemark {
        path: "src/gone.rs".into(),
        ..known("This one is lost.")
    };
    let mine = ReviewDraft {
        lost: vec![gone.clone()],
        ..draft(vec![])
    };
    for (key, text) in [('s', Some("This one is lost. Or not.")), ('x', None)] {
        let mut ui = changes(with(|s| s.reviews.push(mine.clone())));
        ui.right_click("This one is lost.");
        assert!(ui.shows("Change note (c)"), "{}", ui.text());
        ui.key(ESC);
        ui.click("This one is lost.");
        assert!(ui.hints().contains("c Change note"), "{}", ui.text());
        let effects = ui.keys("c");
        assert!(
            ui.shows("src/gone.rs") && ui.shows("Ctrl+x Delete"),
            "{}",
            ui.text()
        );
        let effects = answered(&mut ui, effects, mine.clone());
        tell(&mut ui, looks(&effects), Some(found()));
        ui.keys(" Or not.");
        let (_, request) = saved(&ui.ctrl(key));
        let DraftRequest::Note { was, now, .. } = request else {
            panic!("{request:?}");
        };
        assert_eq!(was, Some(Box::new(gone.clone())));
        assert_eq!(now.map(|now| now.body).as_deref(), text);
    }
}

/// The agent ended, and its folder was cleared away.
#[test]
fn notes_outlive_their_folder() {
    let mine = draft(vec![known("Why public?")]);
    let other = NotedBranch::new(&found().repo, "PAY-9-other-story");
    let other = ReviewDraft {
        of: NotesOf::Folder(other),
        ..draft(vec![known("Another story.")])
    };
    let mut ui = changes(with(|s| s.reviews.extend([mine.clone(), other])));
    let ask = look_after(&mut ui, 60);
    tell(&mut ui, ask, None);
    assert!(ui.shows("There is no work folder"), "{}", ui.text());
    assert!(
        ui.shows("Why public?") && !ui.shows("Another story."),
        "{}",
        ui.text()
    );

    ui.click("Why public?");
    let effects = ui.keys("c");
    let (ask, request) = asks(&effects);
    assert_eq!(request, DraftRequest::Read(branch()));
    answers(&mut ui, ask, Some(mine));
    let (_, request) = saved(&ui.ctrl('x'));
    let DraftRequest::Note { of, was, now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!((of, now), (branch(), None));
    assert_eq!(was, Some(Box::new(known("Why public?"))));
}

/// One about three lines, and one on the last of them alone.
#[test]
fn the_note_under_the_cursor_is_the_one_that_opens() {
    let mut ui = changes(snapshot());
    ui.keys("Vjj");
    let (ask, _) = asks(&ui.keys("c"));
    answers(&mut ui, ask, None);
    ui.keys("About three.");
    let (_, request) = saved(&ui.ctrl('s'));
    let DraftRequest::Note { now, .. } = request else {
        panic!("{request:?}");
    };
    let three = LineRemark {
        id: Uuid::from_u128(5),
        ..*now.expect("a note")
    };
    let (from, to) = (note("").line, note("").line + 2);
    assert_eq!((three.from, three.line), (Some(from), to));
    let last = LineRemark {
        id: Uuid::from_u128(6),
        from: None,
        body: "About one.".into(),
        ..three.clone()
    };
    let mine = draft(vec![three.clone(), last.clone()]);
    for its in [three, last] {
        let (mut ui, effects) = form_on(&mine, &its.body);
        let (ask, _) = asks(&effects);
        answers(&mut ui, ask, Some(mine.clone()));
        assert!(ui.shows(&its.body), "{}", ui.text());
        let (_, request) = saved(&ui.ctrl('x'));
        let DraftRequest::Note { was, .. } = request else {
            panic!("{request:?}");
        };
        assert_eq!(was, Some(Box::new(its)));
    }
    let ui = changes(with(|s| s.reviews.push(mine.clone())));
    let lead = format!("Your note on lines {from}-{to}: About three.");
    assert!(
        ui.shows(&lead) && ui.shows("Your note: About one."),
        "{}",
        ui.text()
    );
}

/// Nobody finds the file by the name that is shown.
#[test]
fn a_file_with_hidden_signs_in_its_name_gets_no_note() {
    let mut ui = changes(snapshot());
    let mut now_there = found();
    now_there.changes.head = Sha::of_files("aa01");
    for file in &mut now_there.changes.files {
        file.has_odd_path = file.path == NEW;
    }
    let ask = look_after(&mut ui, 60);
    tell(&mut ui, ask, Some(now_there));
    ui.click(INSIDE);
    assert_eq!(ui.keys("c"), []);
    let why = "signs in its name that can't be shown";
    assert!(ui.bottom().contains(why), "{}", ui.text());
}

/// A story that an agent builds by itself. Its branch is the one of the made-up folder.
fn built_by(change: impl FnOnce(&mut WorkView)) -> Snapshot {
    let found = found();
    one(|work| {
        work.has_begun = true;
        work.since = ago(9);
        (work.repo, work.branch) = (found.repo, found.branch);
        work.phase = Phase::Doing(Step::Test);
        work.hold = Some(Hold::Paused);
        change(work);
    })
}

/// The changes in its folder.
fn in_changes(s: Snapshot) -> Ui {
    let mut ui = detail(s, story(155));
    ui.keys("4");
    ui.size = (100, 45);
    let (ask, at) = ui.looks_for(now()).expect("a look");
    assert_eq!(at, Subject::FolderChanges(FolderOwner::Work(id(1))));
    tell_of_work(&mut ui, ask, found());
    ui
}

fn tell_of_work(ui: &mut Ui, ask: u64, found: FolderChanges) {
    let answer = Ok(Box::new(Content::FolderChanges(Some(Box::new(found)))));
    let at = Subject::FolderChanges(FolderOwner::Work(id(1)));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui.buffer();
}

/// The look that the form wants.
fn look_of_work(effects: &[Effect]) -> u64 {
    let mut looks = effects.iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::Look { ask, at, .. }) => {
            assert_eq!(*at, Subject::FolderChanges(FolderOwner::Work(id(1))));
            Some(*ask)
        }
        _ => None,
    });
    looks.next_back().expect("a look")
}

#[test]
fn an_agent_that_works_by_itself_gets_notes_on_its_files() {
    let mine = older(vec![known("Why public?")]);
    let mut ui = in_changes(built_by(|_| {}));
    ui.click(INSIDE);
    ui.keys("c");
    assert!(ui.shows("until you give it to the agent"), "{}", ui.text());

    let s = built_by(|_| {});
    let reviews = vec![mine.clone()];
    let mut ui = in_changes(Snapshot { reviews, ..s });
    assert!(ui.shows("Give notes"), "{}", ui.text());
    let mut effects = ui.keys("C");
    let (ask, request) = asks(&effects);
    assert_eq!(request, DraftRequest::Read(branch()));
    effects.extend(answers(&mut ui, ask, Some(mine)));
    // Until the files are here, nobody knows where its line is.
    assert!(ui.shows("0 of 1 go along"), "{}", ui.text());
    let moved = with_lines_above(3);
    tell_of_work(&mut ui, look_of_work(&effects), moved.clone());
    insta::assert_snapshot!(ui.text());

    ui.keys("Also this");
    let request = asked_once(&ui.ctrl('s')).1;
    let note = moved_to(&moved);
    let what = UserWish::SendNotes {
        text: "Also this".into(),
        notes: vec![Noted {
            note,
            commit: Some(moved.changes.head),
            may_not_fit: false,
            is_wanted: false,
        }],
    };
    let (work, seen) = (id(1), ago(9));
    assert_eq!(request, WorkRequest::Tell { work, seen, what });
}

/// The note as it is in these changes.
fn moved_to(found: &FolderChanges) -> LineRemark {
    let mine = older(vec![known("Why public?")]);
    mine.moved_to(&found.changes).lines.remove(0)
}

/// Its lines say nothing about notes on the branch of the work.
#[test]
fn files_of_another_branch_place_no_notes() {
    let mine = older(vec![known("Why public?")]);
    let reviews = vec![mine.clone()];
    let s = Snapshot {
        reviews,
        ..built_by(|_| {})
    };
    let mut ui = in_changes(s);
    let mut effects = ui.keys("C");
    let (ask, _) = asks(&effects);
    effects.extend(answers(&mut ui, ask, Some(mine)));
    let other = FolderChanges {
        branch: "main-2".into(),
        ..found()
    };
    tell_of_work(&mut ui, look_of_work(&effects), other);
    assert!(ui.shows("0 of 1 go along"), "{}", ui.text());
}

#[test]
fn the_user_hears_why_an_agent_can_not_have_notes_yet() {
    type Change = fn(&mut WorkView);
    let mine = || vec![draft(vec![known("Why public?")])];
    let cases: [(Change, &str); 6] = [
        (|work| work.hold = None, "Pause it on the Agent tab"),
        (
            |work| {
                work.hold = None;
                splits(work, PartState::Open);
            },
            "This work was split, so it only waits",
        ),
        (
            |work| work.phase = Phase::Doing(Step::Plan),
            "The agent hasn't built anything yet",
        ),
        (
            // It isn't stopped for nothing.
            |work| (work.phase, work.hold) = (Phase::Doing(Step::Plan), None),
            "The agent hasn't built anything yet",
        ),
        (
            |work| (work.phase, work.hold) = (Phase::Queued, None),
            "The agent hasn't built anything yet",
        ),
        (|work| work.hold = Some(Hold::TakenOver), "You have"),
    ];
    for (change, why) in cases {
        let s = built_by(change);
        let mut ui = in_changes(Snapshot {
            reviews: mine(),
            ..s
        });
        assert!(!ui.shows("Give notes"), "{}", ui.text());
        assert_eq!(ui.keys("C"), []);
        assert!(ui.shows(why), "{why}:\n{}", ui.text());
    }

    // Without a note, there is nothing to offer. It can still be told something.
    let mut ui = in_changes(built_by(|_| {}));
    assert!(!ui.shows("Give notes"), "{}", ui.text());
    ui.keys("C");
    assert!(ui.shows("Say what the agent should do."), "{}", ui.text());
}

/// Its text is there from the start, so nobody has to wait until the folder was read again.
#[test]
fn a_note_that_is_there_can_be_deleted_at_once() {
    let mine = older(vec![known("Why public?")]);
    let (mut ui, effects) = form_on(&mine, "Your note: Why public?");
    answered(&mut ui, effects, mine);
    let (_, request) = saved(&ui.ctrl('x'));
    let DraftRequest::Note { was, now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(was.expect("the note").id, known("").id);
    assert_eq!(now, None);
}

/// The engine would put it at its old line, below other code.
#[test]
fn the_engine_hears_that_a_note_has_no_line() {
    let gone = LineRemark {
        path: "src/gone.rs".into(),
        ..known("Lost.")
    };
    let mine = ReviewDraft {
        lost: vec![gone],
        ..draft(vec![])
    };
    let (mut ui, effects) = form_on(&mine, "Lost.");
    let effects = answered(&mut ui, effects, mine);
    tell(&mut ui, looks(&effects), Some(found()));
    ui.keys(" A.");
    let (_, request) = saved(&ui.ctrl('s'));
    let is_lost = |request| matches!(request, DraftRequest::Note { is_lost: true, .. });
    assert!(is_lost(request));

    let (mut ui, _) = form(None);
    ui.keys("Why public?");
    assert!(!is_lost(saved(&ui.ctrl('s')).1));
}

/// Another window has another text by now. Nobody may lose what they have typed here.
#[test]
fn typed_words_stay_if_another_window_changes_the_note() {
    let mine = draft(vec![known("Older.")]);
    let theirs = older(vec![known("Older. Theirs.")]);
    let (mut ui, effects) = form_on(&mine, "Your note: Older.");
    ui.keys(" Mine.");
    let effects = answered(&mut ui, effects, theirs.clone());
    tell(&mut ui, looks(&effects), Some(found()));
    assert!(ui.shows("Older. Mine."), "{}", ui.text());

    // Without words of their own, the user sees the new text.
    let (mut ui, effects) = form_on(&mine, "Your note: Older.");
    let effects = answered(&mut ui, effects, theirs);
    tell(&mut ui, looks(&effects), Some(found()));
    assert!(ui.shows("Older. Theirs."), "{}", ui.text());
}

/// The look can be faster than the notes. The next one comes only after half a minute.
#[test]
fn notes_that_come_after_the_look_find_their_lines_in_it() {
    let mut ui = changes(snapshot());
    let mut effects = ui.keys("c");
    let (ask, _) = asks(&effects);
    effects.extend(ui.app.on_tick(now()));
    tell(&mut ui, looks(&effects), Some(with_lines_above(3)));
    answers(&mut ui, ask, Some(older(vec![known("Older.")])));
    assert!(
        ui.shows("Older.") && ui.shows("Ctrl+x Delete"),
        "{}",
        ui.text()
    );
    ui.keys(" Newer.");
    let (_, request) = asks(&ui.ctrl('s'));
    let DraftRequest::Move { now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!(now.lines[0].line, note("").line + 3);
}

/// Same folder, but the agent goes on with a new branch.
#[test]
fn notes_stay_in_sight_when_the_agent_makes_another_branch() {
    let branch = found().branch;
    let mine = draft(vec![known("Why public?")]);
    let foreign = ReviewDraft {
        of: NotesOf::Folder(NotedBranch::new(&found().repo, "PAY-15-limit")),
        ..draft(vec![LineRemark {
            id: Uuid::from_u128(8),
            ..known("Of another story.")
        }])
    };
    let mut ui = changes(with(|s| s.reviews.extend([mine, foreign])));
    let ask = look_after(&mut ui, 60);
    let now = FolderChanges {
        branch: format!("{branch}-again"),
        ..found()
    };
    tell(&mut ui, ask, Some(now));
    let what = format!("These notes of yours are about the branch {branch}.");
    assert!(ui.shows(&what), "{}", ui.text());
    assert!(
        ui.shows("Your note: Why public?") || ui.shows("Why public?"),
        "{}",
        ui.text()
    );
    assert!(!ui.shows("Of another story."), "{}", ui.text());

    // It can still be deleted.
    ui.click("Why public?");
    ui.keys("c");
    let (_, request) = saved(&ui.ctrl('x'));
    let DraftRequest::Note { of, now, .. } = request else {
        panic!("{request:?}");
    };
    assert_eq!((of, now), (self::branch(), None));
}
