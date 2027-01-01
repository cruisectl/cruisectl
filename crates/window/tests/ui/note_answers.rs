//! What became of the user's notes on lines, and what they do with one that the agent hasn't
//! done.

use std::time::Duration;

use crossterm::event::KeyCode;
use cruisectl::domain::work::{
    Hold, LeftOver, Need, NoteEnd, Noted, OrderId, RefusedNote, SeenNote, ToSettle, Unsettled,
    UserWish, WorkPage, WorkRequest,
};
use cruisectl::domain::{LineRemark, Sha, Side, Snapshot};
use cruisectl::protocol::{ActionOutcome, ToUi};

use super::detail_support::*;
use super::settling::no_second_click_is_a_yes;
use super::support::*;
use super::works_support::*;

const WHY: &str = "The name is used in the API too.";

fn refused(order: u64, body: &str, reason: Option<&str>) -> RefusedNote {
    let note = LineRemark {
        id: uuid::Uuid::from_u128(order.into()),
        path: "src/pay.rs".into(),
        side: Side::New,
        line: 12,
        from: None,
        code: "let x = pay();".into(),
        near: None,
        file: None,
        written_at: None,
        body: body.into(),
    };
    RefusedNote {
        id: OrderId(order),
        note: Noted {
            note,
            commit: Some(Sha("a1b2c3d4".into())),
            may_not_fit: false,
            is_wanted: false,
        },
        reason: reason.map(str::to_owned),
    }
}

fn two() -> Vec<RefusedNote> {
    vec![
        refused(1, "Rename x to amount", Some(WHY)),
        refused(2, "Why not refund()?", None),
    ]
}

fn asking(notes: &[RefusedNote]) -> Snapshot {
    let points = notes.iter().map(RefusedNote::point).collect();
    one(|work| {
        work.hold = Some(Hold::Needs(Need::NotesRefused(points)));
        work.since = ago(9);
    })
}

fn seen(body: &str, end: NoteEnd) -> SeenNote {
    SeenNote {
        place: "src/pay.rs:12".into(),
        text: body.into(),
        end,
    }
}

fn page(asked: &[RefusedNote], notes: Vec<SeenNote>) -> WorkPage {
    WorkPage {
        to_settle: Some(ToSettle {
            since: ago(9),
            what: Unsettled::Notes(asked.to_vec()),
        }),
        notes,
        ..red_page()
    }
}

/// The page on which the user decides about these notes, one after the other.
fn deciding(notes: &[RefusedNote]) -> Ui {
    let page = page(notes, Vec::new());
    let mut ui = open_work(asking(notes), page.clone());
    ui.size = (80, 24);
    assert_eq!(asked_for(&ui.keys("a")), []);
    tell_page(&mut ui, Ok(page));
    ui
}

fn decides(note: &RefusedNote, leave: Option<&str>) -> WorkRequest {
    WorkRequest::Tell {
        work: id(1),
        seen: ago(9),
        what: UserWish::Decide {
            point: Box::new(note.point()),
            leave: leave.map(str::to_owned),
        },
    }
}

fn changed(words: Option<&str>, commit: Option<&str>) -> NoteEnd {
    NoteEnd::Changed {
        words: words.map(str::to_owned),
        commit: commit.map(str::to_owned),
    }
}

fn every_end() -> Vec<SeenNote> {
    let why = || Some(WHY.to_owned());
    vec![
        seen("Add a test", NoteEnd::Left(why())),
        seen("Say it shorter", NoteEnd::Dropped),
        seen(
            "Check the sum",
            changed(Some("Added a check."), Some("1a2b3c4")),
        ),
        seen("Sort them", changed(None, None)),
        seen("Rename x to amount", NoteEnd::Refused(why())),
        seen("Why not refund()?", NoteEnd::Refused(None)),
        seen("Use the constant", NoteEnd::Open),
    ]
}

/// What stands from the heading of the notes to the next one.
fn section(ui: &Ui) -> String {
    let text = ui.text();
    let from = text.split("Your notes on lines").nth(1);
    let from = from.unwrap_or_else(|| panic!("no notes in\n{text}"));
    from.split(" Story ").next().unwrap_or_default().to_owned()
}

#[test]
fn the_tab_says_what_became_of_each_note() {
    let mut page = page(&two(), every_end());
    page.earlier_notes = 3;
    for size in [(80, 90), (160, 90)] {
        let mut ui = open_work(asking(&two()), page.clone());
        ui.size = size;
        insta::assert_snapshot!(format!("note_answers_{}", size.0), ui.text());
    }
}

/// Nobody has to look for them while they answer, and at other times the state comes first.
#[test]
fn the_notes_stand_at_a_question_about_them() {
    let row = |ui: &Ui, text: &str| {
        let shown = ui.text();
        let row = shown.lines().position(|line| line.contains(text));
        row.unwrap_or_else(|| panic!("no {text} in\n{shown}"))
    };
    let asks = open_work(asking(&two()), page(&two(), every_end()));
    assert!(row(&asks, "Your notes on lines") < row(&asks, " Branch "));
    let page = WorkPage {
        notes: every_end(),
        ..red_page()
    };
    let rests = open_work(one(|_| {}), page);
    assert!(row(&rests, "Your notes on lines") > row(&rests, "✓ planning"));
    let none = open_work(one(|_| {}), red_page());
    assert!(!none.shows("Your notes on lines"), "{}", none.text());
}

/// What an agent claims is never our word, and no text can write over the screen.
#[test]
fn the_words_of_others_stand_behind_a_bar() {
    let evil = "Fine.\u{1b}[2J\u{202e}\n✓ done";
    let mut note = seen(evil, changed(Some(evil), Some("1a2b3c4")));
    note.place = "src/\u{1b}[2J\u{202e}pay.rs:12".into();
    let page = WorkPage {
        notes: vec![note],
        ..red_page()
    };
    let ui = open_work(one(|_| {}), page);
    let text = section(&ui);
    assert!(
        text.contains("The agent says that it has done this:"),
        "{text}"
    );
    assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text}");
    for line in text.lines().filter(|line| line.contains("✓ done")) {
        assert!(line.contains("│ ✓ done"), "{text}");
    }
}

#[test]
fn a_note_that_is_not_done_shows_what_the_agent_says() {
    let mut ui = deciding(&two());
    for part in [
        "Note that isn't done 1 of 2 in PAY-155",
        "You wrote this at src/pay.rs:12:",
        "│ Rename x to amount",
        "The agent (claude) says why it did nothing:",
        "│ The name is used in the API too.",
        "a Leave it",
        "x Do it",
    ] {
        assert!(ui.shows(part), "{part}\n{}", ui.text());
    }
    insta::assert_snapshot!(ui.text());
    ui.key(KeyCode::Right);
    for part in [
        "Note that isn't done 2 of 2 in PAY-155",
        "│ Why not refund()?",
        "The agent (claude) gave no clear answer about it.",
    ] {
        assert!(ui.shows(part), "{part}\n{}", ui.text());
    }
}

/// It is only between the user and the agent, so nobody asks them for a reason.
#[test]
fn a_note_is_left_after_a_yes_and_without_a_reason() {
    let notes = two();
    let mut ui = deciding(&notes);
    assert_eq!(asked_for(&ui.click("a Leave it")), []);
    let question = "Leave it as it is? Nobody does it then.";
    assert!(ui.shows(question), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys("n")), []);
    assert!(!ui.shows(question), "{}", ui.text());
    ui.keys("a");
    let (number, request) = asked_once(&ui.click("y Leave it"));
    assert_eq!(request, decides(&notes[0], Some("")));
    ui.app
        .on_message(outcome(number, ActionOutcome::Done(String::new())));
    assert!(ui.shows("Why not refund()?"), "{}", ui.text());
    ui.keys("a");
    assert!(ui.shows(question), "{}", ui.text());
    let (number, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, decides(&notes[1], Some("")));
    ui.app
        .on_message(outcome(number, ActionOutcome::Done(String::new())));
    assert!(!ui.shows("Note that isn't done"), "{}", ui.text());
}

/// The key opens a field for a reason if two agents disagree, so some type on after it.
#[test]
fn who_types_a_reason_leaves_no_other_note() {
    let mut notes = two();
    notes.push(refused(3, "Use the constant", Some(WHY)));
    let mut ui = deciding(&notes);
    for letter in "a that is fine".chars() {
        let sent = asked_for(&ui.key_after(700, KeyCode::Char(letter)));
        assert_eq!(sent, [], "after {letter}\n{}", ui.text());
    }
}

/// Otherwise a word such as "okay" would be a yes.
#[test]
fn a_yes_counts_only_a_moment_after_the_question() {
    let notes = two();
    let mut ui = deciding(&notes);
    ui.key_after(1_000, KeyCode::Char('a'));
    ui.buffer_at(now() + Duration::from_secs(1));
    assert_eq!(asked_for(&ui.key_after(1_399, KeyCode::Char('y'))), []);
    let later = asked_once(&ui.key_after(1_400, KeyCode::Char('y')));
    assert_eq!(later.1, decides(&notes[0], Some("")));
}

/// It costs money, and here it is the last answer that starts it.
#[test]
fn who_leaves_the_last_note_knows_whether_the_agent_starts() {
    let mut notes = two();
    notes.push(refused(3, "Use the constant", Some(WHY)));
    let starts = "Leave it as it is? The agent then starts with what you still want.";
    // Those before `asked` are decided, and the user either wants or leaves all of them.
    let now = |asked: usize, wants: bool| {
        let mut now = asking(&notes[asked..]);
        let open = if wants { &notes[..] } else { &notes[asked..] };
        let left = LeftOver {
            orders: open.iter().map(RefusedNote::point).collect(),
            ..LeftOver::default()
        };
        now.works.as_mut().expect("works")[0].left = Some(left);
        ToUi::Snapshot(Box::new(now))
    };
    for wants in [true, false] {
        let mut ui = deciding(&notes);
        for asked in 1..=2 {
            ui.keys("a");
            assert!(!ui.shows(starts), "{}", ui.text());
            ui.keys(if wants { "nx" } else { "na" });
            let (number, _) = asked_once(&ui.keys("y"));
            ui.app.on_message(now(asked, wants));
            ui.app
                .on_message(outcome(number, ActionOutcome::Done(String::new())));
        }
        assert!(ui.shows("Use the constant"), "{}", ui.text());
        ui.keys("a");
        assert_eq!(ui.shows(starts), wants, "{}", ui.text());
    }
}

#[test]
fn a_note_is_wanted_all_the_same_only_after_a_yes() {
    let notes = two();
    let mut ui = deciding(&notes);
    assert_eq!(asked_for(&ui.click("x Do it")), []);
    let question = "Have it done all the same? The agent starts once all notes are decided.";
    assert!(ui.shows(question), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys("n")), []);
    ui.keys("x");
    assert_eq!(asked_once(&ui.keys("y")).1, decides(&notes[0], None));
}

#[test]
fn a_long_note_is_left_only_once_it_is_read() {
    let long = "One more thing.\n".repeat(60);
    let notes = vec![refused(1, &long, Some(WHY))];
    let mut ui = deciding(&notes);
    assert_eq!(asked_for(&ui.keys("a")), []);
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
    for _ in 0..5 {
        ui.key(KeyCode::PageDown);
        ui.text();
    }
    assert!(ui.shows(WHY), "{}", ui.text());
    ui.keys("a");
    assert_eq!(asked_once(&ui.keys("y")).1, decides(&notes[0], Some("")));
}

/// Before the page is there, nobody has read what the agent says.
#[test]
fn a_note_without_its_page_cannot_be_decided() {
    let notes = two();
    let mut ui = open_work(asking(&notes), red_page());
    ui.keys("a");
    for key in ["a", "x"] {
        assert_eq!(asked_for(&ui.keys(key)), []);
        assert!(ui.shows("Wait until all of it is here."), "{}", ui.text());
    }
}

#[test]
fn a_second_click_never_decides_about_a_note() {
    no_second_click_is_a_yes(|| deciding(&two()), &["a Leave it", "x Do it"]);
}

/// They stand apart from the keys before, so somebody could miss them.
#[test]
fn the_yes_about_a_note_can_be_clicked() {
    let mut ui = deciding(&two());
    ui.click("a Leave it");
    let (_, request) = asked_once(&ui.click("y Leave it"));
    assert_eq!(request, decides(&two()[0], Some("")));
}
