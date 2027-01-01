//! Notes on lines go into the terminal of an agent only after the user has seen the whole
//! message, and stay on the computer.

use crossterm::event::KeyCode;
use cruisectl::domain::folder_changes::FolderOwner;
use cruisectl::domain::*;
use cruisectl::protocol::{DraftRequest, Input, ToEngine, ToUi};
use cruisectl::terminal::{Modes, Paste, Screen, View, encode_paste};
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::keymap::KeyMap;

use super::detail_support::*;
use super::support::*;
use super::terminal_support::{ID, room};
use super::works_support::{self, draft_ask, has_notes, question};

const NUMBER: u32 = 85;
const SIZE: (u16, u16) = (80, 30);
pub const MARKS: &str = "\x1b[?2004h> ";

/// An agent in a terminal works on PAY-151, which has a pull request.
fn world(state: SessionState) -> Snapshot {
    with(|s| {
        s.works = Some(Vec::new());
        pr_in(s, NUMBER).story = Some(StoryKey("PAY-151".into()));
        let session = session_in(s, 151);
        session.id = ID;
        session.state = state;
    })
}

pub fn working() -> Snapshot {
    world(SessionState::Working)
}

pub fn note(id: u32, body: &str) -> LineRemark {
    LineRemark {
        id: uuid::Uuid::from_u128(id.into()),
        path: "src/pay.rs".into(),
        side: Side::New,
        line: 10 + id,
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

pub fn draft(lines: Vec<LineRemark>) -> ReviewDraft {
    ReviewDraft {
        of: pr_id(NUMBER).into(),
        head: pr_in(&mut snapshot(), NUMBER).head.clone(),
        verdict: None,
        body: String::new(),
        lines,
        lost: Vec::new(),
        given: Vec::new(),
        folder: None,
        at: now(),
    }
}

fn given(note: LineRemark, commit: Option<Sha>) -> GivenNote {
    GivenNote {
        note,
        commit,
        session: Some(ID),
        at: ago(5),
    }
}

/// Only one that the agent has already got.
pub fn given_one() -> ReviewDraft {
    ReviewDraft {
        given: vec![given(note(2, "Why?"), None)],
        ..draft(Vec::new())
    }
}

/// The tab of agents of the story.
pub fn page(s: Snapshot) -> Ui {
    page_with(KeyMap::default(), s)
}

pub fn page_with(keymap: KeyMap, s: Snapshot) -> Ui {
    let mut ui = Ui::with(App::new(keymap));
    ui.app.on_message(same_version());
    show(&mut ui, s);
    ui.size = SIZE;
    ui.command(":agents");
    ui.keys("/PAY-151");
    ui.key(ENTER);
    ui.keys("gs3");
    ui
}

/// The engine shows all notes that it has.
fn noted(notes: ReviewDraft, s: Snapshot) -> Snapshot {
    Snapshot {
        reviews: vec![notes],
        ..s
    }
}

pub fn form(notes: ReviewDraft) -> Ui {
    let mut ui = page(noted(notes.clone(), working()));
    let effects = ui.keys("C");
    has_notes(&mut ui, &effects, Some(notes));
    ui
}

/// The engine shows what the program has written.
pub fn terminal_shows(ui: &mut Ui, output: &str) {
    ui.buffer();
    ui.app.on_tick(now());
    let mut screen = Screen::new(room(SIZE), 100);
    screen.feed(output.as_bytes());
    let changes = Box::new(screen.view().changes_since(&View::default()));
    ui.app.on_message(ToUi::View {
        session: ID,
        whole: true,
        changes,
    });
}

/// The text that went into the terminal, and the notes that the engine should keep as given.
/// No yes here is one to lines as Enter.
fn pasted(effects: &[Effect]) -> Option<(String, Vec<LineRemark>)> {
    let text = effects.iter().find_map(|effect| match effect {
        Effect::Send(ToEngine::Input {
            session: ID,
            input: Input::Paste {
                text, confirmed, ..
            },
        }) => {
            assert!(!confirmed, "{text}");
            Some(text.clone())
        }
        _ => None,
    })?;
    match draft_ask(effects).1 {
        DraftRequest::Give { of, session, notes } => {
            assert_eq!((of, session), (pr_id(NUMBER).into(), ID));
            Some((text, notes.into_iter().map(|one| one.note).collect()))
        }
        other => panic!("{other:?}"),
    }
}

#[track_caller]
fn shows(ui: &Ui, texts: &[&str]) {
    for text in texts {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }
}

#[test]
fn notes_go_into_the_terminal_after_a_yes() {
    let notes = vec![note(1, "Rename it"), note(2, "Why?")];
    let mut ui = form(draft(notes.clone()));
    insta::assert_snapshot!("the_form", ui.text());

    assert_eq!(ui.ctrl('s'), []);
    terminal_shows(&mut ui, MARKS);
    insta::assert_snapshot!("the_question", ui.text());
    // The user can have typed something there and left it.
    assert!(question(&ui).contains("behind what is typed there already"));

    let effects = ui.keys("y");
    let (text, kept) = pasted(&effects).expect("a paste");
    assert_eq!(kept, notes);
    for part in ["1. src/pay.rs:11", "> let x1 = pay();", "Rename it", "Why?"] {
        assert!(text.contains(part), "{text}");
    }
    shows(&ui, &["If nothing stands before it, press Enter there"]);
}

#[test]
fn after_a_no_nothing_is_pasted_and_all_notes_stay() {
    let mut ui = form(draft(vec![note(1, "Rename it")]));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    assert_eq!(ui.keys("n"), []);
    shows(&ui, &["Nothing was pasted. Your notes are still on the"]);
}

#[test]
fn a_note_that_is_left_out_does_not_go_along() {
    let mut ui = form(draft(vec![note(1, "Rename it"), note(2, "Why?")]));
    ui.keys(" ");
    shows(&ui, &["1 of 2 go along", "[ ] src/pay.rs:11"]);
    ui.click("[x] src/pay.rs:12");
    ui.ctrl('s');
    shows(&ui, &["Take at least one note along."]);
    ui.click("[ ] src/pay.rs:12");
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    let (text, kept) = pasted(&ui.keys("y")).expect("a paste");
    assert_eq!(kept, [note(2, "Why?")]);
    assert!(!text.contains("Rename it"), "{text}");
}

/// A program that takes each line for Enter would do half of it.
#[test]
fn a_program_that_takes_lines_for_enter_gets_nothing() {
    let mut ui = form(draft(vec![note(1, "Rename it")]));
    ui.ctrl('s');
    terminal_shows(&mut ui, "$ ");
    assert_eq!(pasted(&ui.keys("y")), None);
    shows(&ui, &["It would take each line for Enter now"]);
}

#[test]
fn nothing_is_pasted_into_a_terminal_that_nobody_has_seen() {
    let mut ui = form(draft(vec![note(1, "Rename it")]));
    ui.ctrl('s');
    assert_eq!(pasted(&ui.keys("y")), None);
    shows(&ui, &["wasn't on the screen yet"]);
}

/// A pasted text could choose one of its answers.
#[test]
fn an_agent_that_waits_for_an_answer_gets_no_notes() {
    for wants in [
        Wants::Permission,
        Wants::Answer,
        Wants::Login,
        Wants::Unknown,
    ] {
        let mut ui = page(world(waiting(wants)));
        assert_eq!(ui.keys("C"), []);
        shows(&ui, &["It waits for an answer in its terminal."]);

        // It has asked while the form was open, or while the question was.
        let mut ui = form(draft(vec![note(1, "Rename it")]));
        show(&mut ui, world(waiting(wants)));
        assert_eq!(ui.ctrl('s'), []);
        shows(&ui, &["It waits for an answer", "[x] src/pay.rs:11"]);

        let mut ui = form(draft(vec![note(1, "Rename it")]));
        ui.ctrl('s');
        terminal_shows(&mut ui, MARKS);
        show(&mut ui, world(waiting(wants)));
        assert_eq!(pasted(&ui.keys("y")), None);
        shows(&ui, &["It waits for an answer"]);
    }
    let mut ui = page(world(waiting(Wants::Turn)));
    draft_ask(&ui.keys("C"));
}

/// What the question says besides the text, and what a yes pastes.
fn asked_about(state: SessionState) -> (String, bool) {
    let mine = draft(vec![note(1, "Rename it")]);
    let mut ui = form(mine.clone());
    show(&mut ui, noted(mine, world(state)));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    let asked = question(&ui);
    (asked, pasted(&ui.keys("y")).is_some())
}

#[test]
fn the_question_names_what_cruisectl_can_not_see_in_the_terminal() {
    let may_ask = "can't see whether it is asking you something";
    let menu = "If its terminal shows a menu, close that before you paste this.";
    let states = [
        (SessionState::Running { quiet_since: None }, Some(may_ask)),
        (SessionState::Stalled, Some(may_ask)),
        (limited(false), Some(menu)),
        (limited(true), Some(menu)),
        (waiting(Wants::GoOn), Some(menu)),
        (waiting(Wants::Turn), None),
        (SessionState::Working, None),
    ];
    for (state, doubt) in states {
        let (asked, is_pasted) = asked_about(state.clone());
        for known in [may_ask, menu] {
            let is_named = asked.contains(known);
            assert_eq!(is_named, doubt == Some(known), "{state:?}\n{asked}");
        }
        assert!(is_pasted, "{state:?}");
    }
}

/// The limit came while the question was open.
#[test]
fn a_doubt_that_came_later_is_asked_about_before_anything_is_pasted() {
    let mine = draft(vec![note(1, "Rename it")]);
    let mut ui = form(mine.clone());
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    show(&mut ui, noted(mine.clone(), world(limited(false))));
    assert_eq!(pasted(&ui.keys("y")), None);
    assert!(question(&ui).contains("If its terminal shows a menu"));
    ui.buffer();
    ui.app.on_tick(now());
    assert!(pasted(&ui.keys("y")).is_some(), "{}", ui.text());

    // One that is over needs no second yes.
    let mut ui = form(mine.clone());
    show(&mut ui, noted(mine.clone(), world(limited(false))));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    show(&mut ui, noted(mine, working()));
    assert!(pasted(&ui.keys("y")).is_some());
}

/// A yes to the notes, and what the engine says about them then.
fn given_and_then(answer: impl Fn(u64) -> ToUi) -> Ui {
    let mut ui = form(draft(vec![note(1, "Rename it")]));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    let effects = ui.keys("y");
    let number = effects.iter().find_map(|effect| match effect {
        Effect::Send(ToEngine::Input {
            input: Input::Paste { number, .. },
            ..
        }) => Some(*number),
        _ => None,
    });
    ui.app.on_message(answer(number.expect("a paste")));
    ui
}

/// They have left the review by then, so they won't reach GitHub with it.
#[test]
fn notes_that_did_not_get_there_are_said_to_be_on_the_list() {
    let asks = |number| ToUi::AskPaste {
        session: ID,
        number,
    };
    let mut ui = given_and_then(asks);
    assert!(question(&ui).contains("may run each of them"));
    ui.keys("n");
    shows(&ui, &["Nothing was pasted. C lists your notes as given."]);

    // The program can't be reached any more. That is said once.
    let refused = |_| ToUi::Refused {
        session: ID,
        why: "Broken pipe.".into(),
    };
    let mut ui = given_and_then(refused);
    shows(&ui, &["Broken pipe. C lists your notes as given."]);
    ui.app.on_message(refused(0));
    assert!(!ui.shows("lists your notes"), "{}", ui.text());

    // The terminal has ended or is out of view after a yes to the lines.
    let mut ui = given_and_then(asks);
    ui.app.on_message(ToUi::SessionEnded { session: ID });
    ui.keys("y");
    shows(&ui, &["it got no text. C lists your"]);
}

/// Whether the engine asks or refuses, a text of the user is none of their notes.
#[test]
fn another_text_is_not_called_notes() {
    let mut ui = form(draft(vec![note(1, "Rename it")]));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    ui.keys("n");
    ui.app.on_message(ToUi::Refused {
        session: ID,
        why: "Broken pipe.".into(),
    });
    shows(&ui, &["Broken pipe."]);
    assert!(!ui.shows("lists your notes"), "{}", ui.text());
}

#[test]
fn an_agent_that_has_ended_gets_no_notes() {
    assert!(hints(&page(working())).contains("Give notes"));
    let mut ui = page(world(SessionState::Finished));
    assert!(!hints(&ui).contains("Give notes"), "{}", ui.text());
    assert_eq!(ui.keys("C"), []);
    shows(&ui, &["This agent has ended."]);

    // Its terminal has closed, and the next snapshot isn't here yet.
    let mut ui = form(draft(vec![note(1, "Rename it")]));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    ui.app.on_message(ToUi::SessionEnded { session: ID });
    assert_eq!(pasted(&ui.keys("y")), None);
    shows(&ui, &["This agent has ended."]);
}

/// What it shows can be from before, when nobody saw it.
#[test]
fn a_terminal_that_comes_back_has_to_show_its_newest_screen_first() {
    let mut ui = form(draft(vec![note(1, "Rename it")]));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    ui.keys("n");
    ui.command(":board");
    ui.buffer();
    ui.app.on_tick(now());
    ui.keys("/PAY-151");
    ui.key(ENTER);
    ui.key(ENTER);
    ui.keys("gs3");
    let effects = ui.keys("C");
    has_notes(&mut ui, &effects, Some(draft(vec![note(1, "Rename it")])));
    ui.ctrl('s');
    ui.buffer();
    ui.app.on_tick(now());
    assert_eq!(pasted(&ui.keys("y")), None);
    shows(&ui, &["wasn't on the screen yet"]);
}

#[test]
fn without_the_engine_nothing_is_asked_or_pasted() {
    let mut ui = form(draft(vec![note(1, "Rename it")]));
    ui.app.on_disconnect();
    assert_eq!(ui.ctrl('s'), []);
    assert!(!ui.shows("Paste this into"), "{}", ui.text());
    shows(&ui, &["[x] src/pay.rs:11"]);

    let mut ui = form(draft(vec![note(1, "Rename it")]));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    ui.app.on_disconnect();
    assert!(!ui.shows("Paste this into"), "{}", ui.text());
    assert_eq!(pasted(&ui.keys("y")), None);
}

/// An agent without a terminal gets its answer in another way.
#[test]
fn a_work_without_a_terminal_is_not_the_agent_in_one() {
    let mut s = working();
    s.works = works_support::one(|work| work.story = StoryKey("PAY-151".into())).works;
    let mut ui = page(s);
    ui.keys("C");
    assert!(!ui.shows("Give claude your notes"), "{}", ui.text());
}

/// The notes are about files that this agent doesn't have.
#[test]
fn an_agent_in_another_repo_is_not_offered_these_notes() {
    let mut s = working();
    session_in(&mut s, 151).repo = "shop/web".into();
    s.reviews = vec![draft(vec![note(1, "Rename it")])];
    let mut ui = page(s.clone());
    assert!(!hints(&ui).contains("Give notes"), "{}", ui.text());
    // Only those on its own files.
    ui.keys("C");
    let (_, at) = ui.looks_for(now()).expect("a look");
    assert_eq!(at, Subject::FolderChanges(FolderOwner::Session(ID)));
    assert!(!ui.shows("Rename it"), "{}", ui.text());

    // It gets those of its own one, even if only the other has any.
    pr_in(&mut s, 88).story = Some(StoryKey("PAY-151".into()));
    pr_in(&mut s, 88).state = PrState::Open;
    pr_in(&mut s, 88).id.repo = "Shop/Web".into();
    match draft_ask(&page(s).keys("C")).1 {
        DraftRequest::Read(NotesOf::Pr(pr)) => {
            assert_eq!((&*pr.repo, pr.number), ("Shop/Web", 88));
        }
        other => panic!("{other:?}"),
    }
}

/// One with notes, at best the one that was on the screen last.
#[test]
fn the_notes_are_those_of_an_open_pull_request_of_the_story() {
    let mut s = working();
    let others: Vec<u32> = s.prs.iter().map(|pr| pr.id.number).collect();
    let others: Vec<u32> = others.into_iter().filter(|it| *it != NUMBER).collect();
    let all = [NUMBER, others[0], others[1]];
    for number in all {
        let pr = pr_in(&mut s, number);
        pr.story = Some(StoryKey("PAY-151".into()));
        pr.state = PrState::Open;
    }
    let asked = |ui: &mut Ui| match draft_ask(&ui.keys("C")).1 {
        DraftRequest::Read(NotesOf::Pr(pr)) => pr.number,
        other => panic!("{other:?}"),
    };
    let first = asked(&mut page(s.clone()));
    let rest: Vec<u32> = all.into_iter().filter(|it| *it != first).collect();
    let with_notes = |numbers: &[u32]| {
        let review = |number: &u32| ReviewDraft {
            of: pr_id(*number).into(),
            ..draft(vec![note(1, "Rename it")])
        };
        Snapshot {
            reviews: numbers.iter().map(review).collect(),
            ..s.clone()
        }
    };
    assert_eq!(asked(&mut page(with_notes(&rest[..1]))), rest[0]);
    assert_eq!(asked(&mut page(with_notes(&rest[1..]))), rest[1]);

    // Only a verdict is no note.
    let mut judged = with_notes(&[first, rest[1]]);
    judged.reviews[0].lines.clear();
    assert_eq!(asked(&mut page(judged)), rest[1]);

    // The one that was shown last goes first, and also if none has any.
    for s in [with_notes(&all), s.clone()] {
        let mut ui = page(s);
        ui.keys("gs4l");
        let shown = rest.iter().find(|it| ui.shows(&format!("#{it}")));
        let shown = *shown.unwrap_or_else(|| panic!("{}", ui.text()));
        ui.keys("gs3");
        assert_eq!(asked(&mut ui), shown);
    }

    let mut merged = with_notes(&[first]);
    pr_in(&mut merged, first).state = PrState::Merged(now());
    assert_ne!(asked(&mut page(merged)), first);
}

/// They are at the end of the list, and only go along again if the user wants it.
#[test]
fn notes_that_the_agent_got_can_go_again_or_be_deleted() {
    let head = draft(Vec::new()).head;
    let notes = ReviewDraft {
        given: vec![given(note(2, "Why?"), Some(head))],
        ..draft(vec![note(1, "Rename it")])
    };
    let mut ui = form(notes);
    shows(&ui, &["1 of 2 go along", "[ ] src/pay.rs:12 (given) Why?"]);
    assert!(!hints(&ui).contains("Delete") && !ui.shows("x Delete"));
    assert_eq!(ui.keys("x"), [], "it is no given one");

    ui.key(KeyCode::Down);
    ui.keys(" ");
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    let (_, kept) = pasted(&ui.keys("y")).expect("a paste");
    assert_eq!(kept, [note(1, "Rename it"), note(2, "Why?")]);

    let mut ui = form(given_one());
    let (_, request) = draft_ask(&ui.keys("x"));
    let expected = DraftRequest::Forget {
        of: pr_id(NUMBER).into(),
        note: note(2, "").id,
    };
    assert_eq!(request, expected);
}

/// Nobody knows what an agent in a terminal did, but the lines tell whether something changed.
#[test]
fn a_given_note_says_whether_its_lines_have_changed() {
    let old = Some(Sha("0ld".into()));
    let notes = ReviewDraft {
        given: vec![
            given(note(1, "Rename it"), old.clone()),
            given(note(2, "Why?"), old),
        ],
        ..draft(Vec::new())
    };
    let mut ui = page(working());
    let effects = ui.keys("C");
    let next = has_notes(&mut ui, &effects, Some(notes));
    shows(&ui, &["[ ] src/pay.rs:12 (given) Why?"]);
    shown_changes(&mut ui, &next, only_the_first_line());
    // The first one has moved.
    let about = [
        "[ ] src/pay.rs:12 (given, lines not in the change) Why?",
        "[ ] src/pay.rs:41 (given, lines the same) Rename it",
    ];
    shows(&ui, &about);
}

fn says_about_given(changes: Changes) -> Ui {
    let near = Near {
        before: Some("fn pay() {".into()),
        after: Some("done();".into()),
        is_alone: true,
    };
    let note = LineRemark {
        near: Some(near),
        ..note(2, "Why?")
    };
    let notes = ReviewDraft {
        given: vec![given(note, Some(Sha("0ld".into())))],
        ..draft(Vec::new())
    };
    let mut ui = page(working());
    let effects = ui.keys("C");
    let next = has_notes(&mut ui, &effects, Some(notes));
    shown_changes(&mut ui, &next, changes);
    ui
}

#[test]
fn a_given_note_says_no_more_about_its_lines_than_the_change_shows() {
    let rows = |last: &str| {
        let mut changes = only_the_first_line();
        if let ChangeBody::Rows(hunks) = &mut changes.files[0].body {
            hunks[0].lines[1].text = "let x9 = pay();".into();
            hunks[0].lines.push(Row {
                kind: RowKind::Added,
                old: None,
                new: Some(42),
                text: last.into(),
                named: None,
            });
        }
        changes
    };
    let changed = says_about_given(rows("done();"));
    shows(
        &changed,
        &["src/pay.rs:12 (given, lines may have changed) Why?"],
    );
    let elsewhere = says_about_given(rows("other();"));
    shows(&elsewhere, &["(given, lines not in the change) Why?"]);

    let mut too_large = only_the_first_line();
    too_large.files[0].body = ChangeBody::TooLarge;
    shows(
        &says_about_given(too_large),
        &["src/pay.rs:12 (given) Why?"],
    );

    let mut without = only_the_first_line();
    without.files.clear();
    let gone = says_about_given(without.clone());
    shows(&gone, &["(given, file not in the change) Why?"]);
    without.is_cut = true;
    shows(&says_about_given(without), &["src/pay.rs:12 (given) Why?"]);
}

/// The agent reads where the lines are now, in the commit that has them there.
#[test]
fn a_given_note_goes_again_with_the_place_that_its_lines_have_now() {
    let notes = ReviewDraft {
        given: vec![given(note(1, "Rename it"), Some(Sha("0ld".into())))],
        ..draft(Vec::new())
    };
    let mut ui = page(noted(notes.clone(), working()));
    let effects = ui.keys("C");
    let next = has_notes(&mut ui, &effects, Some(notes));
    shown_changes(&mut ui, &next, only_the_first_line());
    ui.keys(" ");
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    let effects = ui.keys("y");
    let head = draft(Vec::new()).head;
    let (text, kept) = pasted(&effects).expect("a paste");
    let place = format!("1. src/pay.rs:41, in {}\n", head.short());
    assert!(text.contains(&place), "{text}");
    assert_eq!(kept[0].line, 41);
    match draft_ask(&effects).1 {
        DraftRequest::Give { notes, .. } => assert_eq!(notes[0].commit, Some(head)),
        other => panic!("{other:?}"),
    }
}

/// Another agent of the story, or the same one before it was resumed.
#[test]
fn a_note_that_went_to_an_earlier_session_says_so() {
    let head = Some(draft(Vec::new()).head);
    let earlier = |id, session| GivenNote {
        session,
        ..given(note(id, "Why?"), head.clone())
    };
    let ui = form(ReviewDraft {
        given: vec![
            earlier(1, Some(uuid::Uuid::from_u128(5))),
            earlier(2, None),
            earlier(3, Some(ID)),
        ],
        ..draft(Vec::new())
    });
    let about = [
        "[ ] src/pay.rs:11 (given to an earlier session) Why?",
        "[ ] src/pay.rs:12 (given to an earlier session) Why?",
        "[ ] src/pay.rs:13 (given) Why?",
    ];
    shows(&ui, &about);
}

/// Its lines are those of the newest commit, so there is nothing to compare.
#[test]
fn a_note_that_was_given_about_the_newest_commit_says_only_that() {
    let head = draft(Vec::new()).head;
    let notes = ReviewDraft {
        given: vec![
            given(note(1, "Rename it"), Some(head)),
            given(note(2, "Why?"), Some(Sha("0ld".into()))),
        ],
        ..draft(Vec::new())
    };
    let mut ui = page(working());
    let effects = ui.keys("C");
    let next = has_notes(&mut ui, &effects, Some(notes));
    shown_changes(&mut ui, &next, only_the_first_line());
    shows(&ui, &["src/pay.rs:11 (given) Rename it"]);
}

fn shown_changes(ui: &mut Ui, effects: &[Effect], changes: Changes) {
    let mut looks = effects.iter().filter_map(|effect| match effect {
        Effect::Send(ToEngine::Look { ask, at }) => Some((*ask, at.clone())),
        _ => None,
    });
    let (ask, at) = looks.next().expect("a question about the changes");
    let answer = Ok(Box::new(Content::Changes(changes)));
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

fn only_the_first_line() -> Changes {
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
        path: "src/pay.rs".into(),
        has_odd_path: false,
        has_odd_old_path: false,
        old_path: None,
        kind: ChangeKind::Modified,
        added: 2,
        removed: 0,
        body: ChangeBody::Rows(vec![hunk]),
    };
    Changes {
        head: draft(Vec::new()).head,
        files: vec![file],
        is_cut: false,
    }
}

#[test]
fn hidden_signs_in_a_note_are_shown_before_the_yes() {
    let mut ui = form(draft(vec![note(1, "safe\u{202e}evil")]));
    ui.ctrl('s');
    terminal_shows(&mut ui, MARKS);
    assert!(question(&ui).contains("safe<U+202E>evil"), "{}", ui.text());
    assert!(question(&ui).contains("hidden signs"), "{}", ui.text());
    // Then nothing is hidden any more, so the engine only asks about lines as Enter.
    let (text, kept) = pasted(&ui.keys("y")).expect("a paste");
    assert!(text.contains("safe<U+202E>evil"), "{text}");
    let modes = Modes {
        paste_marks: true,
        ..Modes::default()
    };
    assert!(matches!(encode_paste(&text, modes), Paste::Ready(_)));
    assert_eq!(kept, [note(1, "safe\u{202e}evil")]);
}

#[test]
fn notes_that_can_not_be_read_are_never_shown_as_none() {
    let mut ui = page(working());
    let (ask, _) = draft_ask(&ui.keys("C"));
    let answer = Err("The disk is broken.".into());
    ui.app.on_message(ToUi::Draft { ask, answer });
    shows(&ui, &["Your notes on lines can't be read"]);
    assert!(!ui.shows("You have no notes here"), "{}", ui.text());

    let ui = form(draft(Vec::new()));
    shows(&ui, &["You have no notes here."]);
}

#[test]
fn a_message_that_is_too_much_is_refused_in_the_form() {
    let refused = |notes: Vec<LineRemark>, why: &str| {
        let mut ui = form(draft(notes));
        assert_eq!(ui.ctrl('s'), []);
        assert!(!ui.shows("Paste this into"), "{}", ui.text());
        shows(&ui, &[why]);
    };
    let many = |count: u32| (1..=count).map(|id| note(id, "Why?"));
    refused(
        many(31).collect(),
        "An agent gets at most 30 notes at once.",
    );
    let long = "a".repeat(20_001);
    let long = vec![note(1, &long), note(2, &long)];
    refused(long, "These notes are too long for one message.");
    // The code counts for the terminal, too.
    let code = vec!["é".repeat(200); 20].join("\n");
    let with_code = many(30).map(|note| LineRemark {
        code: code.clone(),
        ..note
    });
    refused(
        with_code.collect(),
        "These notes are too long for one message.",
    );

    let mut ui = page(working());
    ui.keys("C");
    assert_eq!(ui.ctrl('s'), []);
    shows(&ui, &["Wait until your notes are here."]);
}
