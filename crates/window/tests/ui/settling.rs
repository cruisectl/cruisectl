//! Weakened checks and disputes of agents, which the user has to settle.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use cruisectl::domain::proof::CriterionId;
use cruisectl::domain::review::{
    About, AiFinding, Decision, Described, FindingPlace, FindingState, LeftOut, PlaceFound, Reply,
    Said, Weight,
};
use cruisectl::domain::weakened::{
    ChangedLine, ControlFile, ControlFileNamer, Controls, LinePart, WeakChange, WeakId, WeakKind,
    Weakened,
};
use cruisectl::domain::work::{
    AboutTrial, Answerer, AskedChange, AskedPoint, Dispute, Echo, FindingId, Hold, Need, Open,
    PersonsAnswer, PersonsAnswers, Phase, PointTrial, Step, ToSettle, Unsettled, UserWish,
    WorkPage, WorkRequest,
};
use cruisectl::domain::{Content, RemarkId, Sha, Snapshot};
use cruisectl::protocol::{ActionOutcome, ToUi};
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::support::*;
use super::works_support::*;

const DOWN: KeyCode = KeyCode::PageDown;
const NEXT: KeyCode = KeyCode::Right;
const BEFORE: KeyCode = KeyCode::Left;
const WHY: &str = "Nobody pays in yen";

pub fn told(minutes: i64, what: UserWish) -> WorkRequest {
    WorkRequest::Tell {
        work: id(1),
        seen: ago(minutes),
        what,
    }
}

pub fn asking(hold: Hold) -> Snapshot {
    one(|x| {
        x.hold = Some(hold);
        x.since = ago(9);
        x.last_run = Some(notes(|notes| notes.words = "I had no other way.".into()));
    })
}

fn weak(id: &str) -> WeakId {
    WeakId(id.into())
}

pub fn check(id: &str, name: &str) -> WeakChange {
    WeakChange::Check(Weakened {
        id: weak(id),
        kind: WeakKind::TestWeaker,
        path: format!("tests/{name}.rs"),
        line: Some(3),
        is_old_line: false,
        was: format!("fn {name}() {{\n    assert!(paid);\n}}"),
        now: format!("fn {name}() {{}}"),
        words: format!("The test \"{name}\" checks less now."),
    })
}

fn line(is_new: bool, number: u32, text: &str) -> ChangedLine {
    ChangedLine {
        is_new,
        number,
        below: None,
        parts: vec![LinePart {
            skipped: 0,
            text: text.into(),
        }],
    }
}

pub fn workflow(lines: usize) -> WeakChange {
    let lines = (1..).take(lines);
    let lines = lines.map(|number| line(true, number, &format!("    - run: step {number}")));
    WeakChange::Controls(Controls {
        id: weak("w1"),
        files: vec![ControlFile {
            path: ".github/workflows/ci.yml".into(),
            old_path: None,
            named_by: None,
            words: vec!["This file is new.".into()],
            lines: lines.collect(),
            hidden_old: 0,
            hidden_new: 0,
        }],
        more: 0,
    })
}

fn weakened(ids: &[&str]) -> Hold {
    Hold::Weakened(ids.iter().map(|id| weak(id)).collect())
}

pub fn page(minutes: i64, what: Unsettled) -> WorkPage {
    WorkPage {
        to_settle: Some(ToSettle {
            since: ago(minutes),
            what,
        }),
        ..red_page()
    }
}

fn changes(minutes: i64, changes: Vec<WeakChange>) -> WorkPage {
    let asked = changes.into_iter().map(|change| AskedChange {
        id: change.id().clone(),
        change: Some(change),
    });
    page(minutes, Unsettled::Weakened(asked.collect()))
}

/// A work that asks about these checks, with the page open that shows the first of them.
pub fn weakened_page(all: Vec<WeakChange>) -> Ui {
    let ids = all.iter().map(|change| change.id().clone()).collect();
    settling(asking(Hold::Weakened(ids)), changes(9, all))
}

/// Whoever sees nothing happen clicks again. The first click asks for a yes, and the second one
/// must not be it, wherever on the key it was.
pub fn no_second_click_is_a_yes(page: impl Fn() -> Ui, keys: &[&str]) {
    for key in keys {
        let (left, row) = page().place_of(key);
        for column in left..left + u16::try_from(key.len()).expect("a short key") {
            for after in [450, 700, 1500] {
                let mut ui = page();
                let sent = asked_for(&ui.click_again((column, row), after));
                assert_eq!(sent, [], "{key}, column {}, {after} ms", column - left);
            }
        }
    }
}

pub fn settling(s: Snapshot, page: WorkPage) -> Ui {
    let mut ui = open_work(s, page.clone());
    ui.size = (80, 24);
    assert_eq!(asked_for(&ui.keys("a")), []);
    tell_page(&mut ui, Ok(page));
    ui
}

fn said(text: &str) -> Said {
    Said::of(text).expect("words")
}

/// Why somebody has to look at a comment that nobody has answered.
#[test]
fn a_question_says_why_a_comment_can_hold_the_words_of_a_stranger() {
    let shown_with = |bot: Option<&str>, stranger: Option<&str>, editor: Option<&str>| {
        let mut asked = point("comment/r1", "It rounds down");
        asked.point = Open::Remark(RemarkId("r1".into()));
        asked.reason = None;
        asked.echo = Echo {
            bot: bot.map(Into::into),
            stranger: stranger.map(Into::into),
            editor: editor.map(Into::into),
        };
        all_of(settling(
            asking(disputed(&[asked.point.clone()])),
            page(9, Unsettled::Disputed(dispute(vec![asked]))),
        ))
    };
    let shown = |bot: Option<&str>, stranger: Option<&str>| shown_with(bot, stranger, None);
    let of_bot = [
        "repeat their words, and “helper[bot]”",
        "to ai_reviewers there, and you",
    ];
    let of_stranger = ["“mallory” wrote in this thread before the AI did"];
    let text = shown(Some("helper[bot]"), Some("mallory\u{202e}"));
    let title = ["Comment of an AI in PAY-155", "│ It rounds down"];
    for part in title.iter().chain(&of_bot).chain(&of_stranger) {
        assert!(text.contains(part), "{part}\n{text}");
    }
    for other in ["Disagreement", "looked at this", "\u{202e}"] {
        assert!(!text.contains(other), "{other}\n{text}");
    }
    let one = shown(Some("helper[bot]"), None);
    assert!(!one.contains(of_stranger[0]), "{one}");
    let other = shown(None, Some("mallory"));
    assert!(!other.contains(of_bot[1]), "{other}");
    // To name a person again doesn't help.
    let person = shown(Some("helper"), None);
    assert!(
        person.contains("this is the account of a person"),
        "{person}"
    );
    assert!(!person.contains(of_bot[1]), "{person}");

    let of_editor = "The words can be those of “lena” and not those of the AI.";
    let changed = shown_with(None, None, Some("le\u{202e}na"));
    let start = "This stands under the name of another AI, but “lena” has changed it on GitHub:";
    for part in title.iter().chain([&of_editor, &start]) {
        assert!(changed.contains(part), "{part}\n{changed}");
    }
    assert!(!changed.contains("Another AI wrote this"), "{changed}");
    assert!(!changed.contains("Disagreement"), "{changed}");
    let unknown = shown_with(None, None, Some("ghost"));
    let nobody = "but somebody whom GitHub doesn't name has changed it on GitHub:";
    assert!(unknown.contains(nobody), "{unknown}");
    assert!(!person.contains("has changed it"), "{person}");
}

/// `x` gives the text to an agent, and it works before anybody has read to the end.
#[test]
fn the_first_screen_says_who_has_changed_a_long_comment() {
    let mut asked = point("comment/r1", "It rounds down");
    asked.point = Open::Remark(RemarkId("r1".into()));
    asked.reason = None;
    let words = "Rounds down for amounts above one hundred. ".repeat(80);
    let finding = asked.finding.as_mut().expect("a finding");
    finding.words = Said::of_comment(&words, false).expect("words");
    asked.echo.editor = Some("lena".into());
    let ui = settling(
        asking(disputed(&[asked.point.clone()])),
        page(9, Unsettled::Disputed(dispute(vec![asked]))),
    );

    assert!(ui.shows("“lena” has changed it"), "{}", ui.text());
}

/// Nobody may take it for what they have written themselves.
#[test]
fn an_answer_that_somebody_has_changed_says_so() {
    let shown = |name: &str, is_yours, who, editor: &str| {
        let mut asked = point("comment/r1", "It rounds down");
        asked.point = Open::Remark(RemarkId("r1".into()));
        asked.reason = None;
        asked.answers.shown = vec![PersonsAnswer {
            name: name.into(),
            is_yours,
            editor: Some(editor.into()),
            who,
            text: "Buy gold".into(),
        }];
        let text = all_of(settling(
            asking(disputed(&[asked.point.clone()])),
            page(9, Unsettled::Disputed(dispute(vec![asked]))),
        ));
        // Where a line ends doesn't matter here.
        let text = text.replace('❯', " ");
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let yours = shown("alex", true, Answerer::Writer, "le\u{202e}na");
    let changed = "You have answered, but “lena” has changed that on GitHub, so it doesn't count as \
        your word:";
    assert!(yours.contains(changed), "{yours}");
    assert!(yours.contains("│ Buy gold"), "{yours}");
    assert!(!yours.contains("You have answered:"), "{yours}");
    for (who, rights) in [
        (Answerer::Writer, "Both may change this repo:"),
        (Answerer::Reader, "One of them can't change this repo:"),
        (
            Answerer::Unknown,
            "GitHub doesn't tell whether both may change this repo:",
        ),
    ] {
        let text = shown("nina", false, who, "ghost");
        let start = "“nina” has answered, and somebody whom GitHub doesn't name has changed that \
            on GitHub.";
        assert!(text.contains(&format!("{start} {rights}")), "{text}");
    }
}

/// The user must not take a part of it for all.
#[test]
fn the_page_says_that_a_comment_can_go_on() {
    let more = "an agent gets no more than this";
    let shown = |words: Said, is_comment: bool| {
        let mut asked = point("comment/r1", "It rounds down");
        asked.finding.as_mut().expect("a finding").words = words;
        if is_comment {
            asked.point = Open::Remark(RemarkId("r1".into()));
        }
        let hold = disputed(&[asked.point.clone()]);
        let page = page(9, Unsettled::Disputed(dispute(vec![asked])));
        all_of(settling(asking(hold), page))
    };
    let cut = || Said::of_comment("It rounds", true).expect("words");
    assert!(shown(cut(), true).contains(more));
    assert!(!shown(said("It rounds"), true).contains(more));
    // Of what our reviewer writes, an agent gets all.
    assert!(!shown(cut(), false).contains(more));
}

pub fn finding(id: &str) -> Open {
    Open::Finding(FindingId(id.into()))
}

pub fn point(id: &str, words: &str) -> AskedPoint {
    AskedPoint {
        point: finding(id),
        finding: Some(AiFinding {
            id: FindingId(id.into()),
            about: About::Code,
            criterion: None,
            place: Some(FindingPlace {
                path: "src/pay.rs".into(),
                line: Some(12),
                found: PlaceFound::Yes,
            }),
            words: said(words),
            weight: Weight::High,
            state: FindingState::Rejected {
                reason: said(WHY),
                reply: Reply::No,
            },
            decision: None,
            seen: Sha("a1".into()),
            more: None,
        }),
        criterion: None,
        reason: Some(WHY.into()),
        trial: None,
        is_answer_lost: false,
        answers: PersonsAnswers::default(),
        echo: Echo::default(),
    }
}

pub fn dispute(points: Vec<AskedPoint>) -> Dispute {
    Dispute {
        by: Some("opencode".into()),
        points,
        description: Some(Described::Fits),
        checked: vec!["The form".into()],
        left_out: LeftOut::default(),
    }
}

fn disputed(points: &[Open]) -> Hold {
    Hold::Needs(Need::Disputed(points.to_vec()))
}

fn dispute_page(dispute: Dispute) -> Ui {
    let points: Vec<Open> = dispute.points.iter().map(|one| one.point.clone()).collect();
    settling(
        asking(disputed(&points)),
        page(9, Unsettled::Disputed(dispute)),
    )
}

/// All that a page says, in one high window and without the borders of the rows.
pub fn all_of(mut ui: Ui) -> String {
    ui.size = (120, 70);
    ui.text()
}

/// The words of the user are the only thing that others learn about it.
#[test]
fn a_weakened_check_is_accepted_only_with_a_reason() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    for text in [
        "Weakened check in PAY-155",
        "\"it_pays\" checks less now.",
        "line 3 of this file",
        "tests/it_pays.rs",
        "    assert!(paid);",
        "fn it_pays() {}",
        "I had no other way.",
    ] {
        assert!(ui.shows(text), "{text}\n{}", ui.text());
    }

    ui.keys("a");
    assert!(
        ui.shows("Others can read your reason in the pull request."),
        "{}",
        ui.text()
    );
    for nothing in ["", " ", "?!"] {
        ui.keys(nothing);
        assert_eq!(asked_for(&ui.ctrl('s')), [], "{nothing:?}");
        assert!(ui.shows("Write why this is fine."), "{}", ui.text());
    }
    ui.keys(" It was a bad test ");
    let (number, request) = asked_once(&ui.ctrl('s'));

    let reason = "?! It was a bad test".into();
    let checks = vec![weak("w1")];
    assert_eq!(request, told(9, UserWish::Accept { checks, reason }));
    assert!(ui.shows("It was a bad test"), "it stays until it is saved");
    ui.app
        .on_message(outcome(number, ActionOutcome::Done(String::new())));
    assert!(!ui.shows("It was a bad test"), "{}", ui.text());
}

/// Each of them needs a yes of its own.
#[test]
fn only_the_check_on_the_screen_is_accepted() {
    let mut ui = weakened_page(vec![check("w1", "it_pays"), check("w2", "it_fails")]);
    assert!(ui.shows("Weakened check 1 of 2"), "{}", ui.text());
    ui.key(BEFORE);
    assert!(ui.shows("Weakened check 1 of 2"), "{}", ui.text());
    ui.click("→ Next");
    ui.key(NEXT);
    assert!(ui.shows("Weakened check 2 of 2"), "{}", ui.text());
    assert!(ui.shows("it_fails"), "{}", ui.text());
    assert!(!ui.shows("it_pays"), "{}", ui.text());
    ui.keys("aOld");
    let (_, request) = asked_once(&ui.ctrl('s'));
    let checks = vec![weak("w2")];
    let reason = "Old".into();
    assert_eq!(request, told(9, UserWish::Accept { checks, reason }));
}

#[test]
fn nobody_accepts_what_they_have_not_read_to_the_end() {
    let mut ui = weakened_page(vec![workflow(40)]);
    assert!(ui.shows("+   1     - run: step 1"), "{}", ui.text());
    ui.keys("aIt was old");
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
    for _ in 0..8 {
        ui.key(DOWN);
        ui.buffer();
    }
    assert!(ui.shows("step 40"), "{}", ui.text());
    assert!(!ui.shows("Read it to the end first."), "{}", ui.text());
    assert_eq!(asked_for(&ui.ctrl('s')).len(), 1);
}

/// The keys for moving are the same as everywhere.
#[test]
fn one_key_leads_to_the_end_of_a_long_check_and_one_back() {
    let mut ui = weakened_page(vec![workflow(40)]);
    let start = ui.text();
    for (to_end, to_start) in [("G", "gg"), ("GG", "g")] {
        ui.keys(to_end);
        assert!(ui.shows("step 40"), "{}", ui.text());
        ui.keys(to_start);
        assert_eq!(ui.text(), start);
    }
    ui.ctrl('d');
    assert_ne!(ui.text(), start);
    ui.ctrl('u');
    assert_eq!(ui.text(), start);
}

/// Who doesn't look up types on, and `x` and `y` are in many words.
#[test]
fn letters_after_an_early_a_are_never_keys() {
    let slowly = |ui: &mut Ui| {
        let mut time = now() + Duration::from_secs(60);
        ui.buffer_at(time);
        for letter in "aThrough the proxy now, by any way".chars() {
            time += Duration::from_millis(500);
            let effects = ui.app.on_key(KeyCode::Char(letter).into(), time);
            assert_eq!(asked_for(&effects), [], "{letter}");
            ui.buffer_at(time);
        }
    };
    // Not read to its end, not here yet, and lost.
    let mut unread = weakened_page(vec![workflow(40)]);
    slowly(&mut unread);
    assert!(unread.shows("Through the proxy now"), "{}", unread.text());
    let mut late = settling(
        asking(weakened(&["w1"])),
        changes(12, vec![check("w1", "it_pays")]),
    );
    slowly(&mut late);
    assert!(late.shows("Through the proxy now"), "{}", late.text());
    let gone = AskedChange {
        id: weak("w1"),
        change: None,
    };
    let lost = page(9, Unsettled::Weakened(vec![gone]));
    slowly(&mut settling(asking(weakened(&["w1"])), lost));
}

/// What comes next has another end.
#[test]
fn each_check_has_to_be_read() {
    let mut long = workflow(40);
    if let WeakChange::Controls(controls) = &mut long {
        controls.id = weak("w2");
    }
    let mut ui = weakened_page(vec![check("w1", "it_pays"), long]);
    ui.buffer();
    ui.key(NEXT);
    ui.keys("a");
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
}

#[test]
fn the_wheel_moves_a_long_text() {
    let mut ui = weakened_page(vec![workflow(40)]);
    ui.key(KeyCode::Down);
    ui.keys("j");
    assert!(!ui.shows("decide what is checked"), "{}", ui.text());
    ui.key(KeyCode::Up);
    ui.keys("k");
    assert!(ui.shows("decides what is checked"), "{}", ui.text());
}

#[test]
fn a_weakened_check_is_undone_only_after_a_yes() {
    let mut ui = weakened_page(vec![check("w1", "it_pays"), check("w2", "it_fails")]);
    assert_eq!(asked_for(&ui.keys("x")), []);
    assert!(ui.shows("Have all of them undone?"), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys("n")), []);
    assert_eq!(asked_for(&ui.keys("y")), [], "nothing was asked");
    ui.click("x Undo");
    let (_, request) = asked_once(&ui.click("y Undo"));
    assert_eq!(request, told(9, UserWish::Undo));

    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("x");
    assert!(ui.shows("Have it undone?"), "{}", ui.text());
}

/// A yes to it would be one to anything.
#[test]
fn what_nobody_knows_is_neither_accepted_nor_undone() {
    let known = AskedChange {
        id: weak("w1"),
        change: Some(check("w1", "it_pays")),
    };
    let lost = AskedChange {
        id: weak("w2"),
        change: None,
    };
    let hold = weakened(&["w1", "w2"]);
    let page = page(9, Unsettled::Weakened(vec![known, lost]));
    let mut ui = settling(asking(hold), page);
    // The agent would have to undo both.
    ui.keys("x");
    assert!(ui.shows("Nobody knows what it was."), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys("y")), []);
    ui.key(NEXT);
    ui.keys("a");
    assert!(
        ui.shows("Run cruisectl stop, then start cruisectl"),
        "{}",
        ui.text()
    );
    assert!(!ui.shows("Others can read"), "{}", ui.text());
}

#[test]
fn before_the_page_is_there_nothing_can_be_answered() {
    let s = || asking(weakened(&["w1"]));
    let mut ui = open_work(s(), changes(9, vec![check("w1", "it_pays")]));
    ui.size = (80, 24);
    ui.keys("a");
    ui.keys("x");
    assert!(ui.shows("Wait until all of it is here."), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys("y")), []);
    ui.keys("aIt was old");
    assert!(ui.shows("Wait until all of it is here."), "{}", ui.text());
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    tell_page(&mut ui, Err("The disk is full."));
    assert!(ui.shows("The disk is full."), "{}", ui.text());
    ui.keys("a");
    assert!(ui.shows("Wait until all of it is here."), "{}", ui.text());

    // It is about an older question.
    let mut ui = settling(s(), changes(12, vec![check("w1", "it_pays")]));
    ui.keys("a");
    assert!(ui.shows("Wait until all of it is here."), "{}", ui.text());
}

/// The files control what is checked, and not all of them can be shown.
#[test]
fn what_is_not_shown_is_named() {
    let mut change = workflow(1);
    let WeakChange::Controls(controls) = &mut change else {
        panic!("files");
    };
    controls.more = 2;
    let file = &mut controls.files[0];
    file.old_path = Some("ci/old.yml".into());
    file.hidden_old = 1;
    file.hidden_new = 3;
    file.lines[0].below = Some(vec![LinePart {
        skipped: 0,
        text: "steps:".into(),
    }]);
    file.lines[0].parts[0].skipped = 7;
    let text = all_of(weakened_page(vec![change]));
    for part in [
        "These 3 files decide what is checked",
        ".github/workflows/ci.yml",
        "ci/old.yml",
        "This file is new.",
        "steps:",
        "[7 characters]",
        "Not shown here: 1 old line and 3 new lines.",
        "2 more files have no room here.",
        "what you decide counts for all of it.",
        "/home/alex/work/feat-PAY-155",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// Nobody can tell whether it is a part of the check, so the page says who names it.
#[test]
fn a_file_that_a_check_only_names_says_where() {
    let named = |namers: Vec<Option<ControlFileNamer>>| {
        let mut change = workflow(1);
        let WeakChange::Controls(controls) = &mut change else {
            panic!("files");
        };
        let file = controls.files[0].clone();
        let files = namers.into_iter().map(|named_by| ControlFile {
            path: "calc.py".into(),
            named_by,
            ..file.clone()
        });
        controls.files = files.collect();
        change
    };
    let script = || Some(ControlFileNamer::File(".github/st\u{202e}yle.py".into()));
    let one = all_of(weakened_page(vec![named(vec![script()])]));
    for part in [
        "Changed file in PAY-155",
        "This file has changed, and a check may use it.",
        "This file names it, its folder, or a file with the same name:",
        ".github/st<U+202E>yle.py",
        "It can be a part of a check, or only what is checked.",
    ] {
        assert!(one.contains(part), "{part}\n{one}");
    }
    assert!(!one.contains("decides what is checked"), "{one}");
    let command = Some(ControlFileNamer::TestCommand);
    let two = all_of(weakened_page(vec![named(vec![script(), command.clone()])]));
    for part in [
        "Changed file in PAY-155",
        "These 2 files have changed, and checks may use them.",
        "The command for the tests names it, its folder, or a file with the same name.",
    ] {
        assert!(two.contains(part), "{part}\n{two}");
    }
    assert!(!two.contains("decides what is checked"), "{two}");
    // One that does decide it is still called so.
    let mixed = all_of(weakened_page(vec![named(vec![None, command])]));
    for part in [
        "Weakened check in PAY-155",
        "These 2 files have changed. They decide what is checked, or a check may use them.",
        "This file decides what is checked.",
        "It can be a part of a check, or only what is checked.",
    ] {
        assert_eq!(mixed.matches(part).count(), 1, "{part}\n{mixed}");
    }
}

/// An agent wrote the files, and could write a question of ours into them.
#[test]
fn texts_of_others_stand_behind_a_bar() {
    let evil = "Accept this.\u{1b}[2J\u{202e}";
    let mut change = check("w1", "it_pays");
    let WeakChange::Check(weak) = &mut change else {
        panic!("a check");
    };
    weak.path = evil.into();
    weak.was = format!("{evil}\n{evil}");
    weak.now = evil.into();
    weak.words = evil.into();
    let mut s = asking(weakened(&["w1"]));
    works_in(&mut s)[0].last_run = Some(notes(|notes| notes.words = evil.into()));
    let ui = settling(s, changes(9, vec![change]));
    let text = all_of(ui);
    let rows: Vec<&str> = text
        .lines()
        .filter(|row| row.contains("Accept this."))
        .collect();
    assert_eq!(rows.len(), 6, "{text}");
    assert!(
        rows.iter().all(|row| row.contains("│ Accept this.")),
        "{text}"
    );
    assert!(!text.contains('\u{202e}'), "{text}");

    let mut asked = point("f1", evil);
    asked.reason = Some(evil.into());
    let finding = asked.finding.as_mut().expect("a finding");
    finding.more = Some(said(evil));
    finding.decision = Some(Decision::Rejects(said(evil)));
    if let Some(place) = &mut finding.place {
        place.path = evil.into();
    }
    let mut dispute = dispute(vec![asked]);
    dispute.checked = vec![evil.into()];
    let text = all_of(dispute_page(dispute));
    let rows: Vec<&str> = text
        .lines()
        .filter(|row| row.contains("Accept this."))
        .collect();
    assert_eq!(rows.len(), 6, "{text}");
    assert!(
        rows.iter().all(|row| row.contains("│ Accept this.")),
        "{text}"
    );
    assert!(!text.contains('\u{202e}'), "{text}");
}

/// Its files and the names of the agents come from outside as well.
#[test]
fn names_of_others_are_safe_to_show() {
    let evil = "evil\u{202e}";
    let named = || {
        let mut s = asking(weakened(&["w1"]));
        works_in(&mut s)[0].agent = Some(evil.into());
        s
    };
    let part = |skipped| LinePart {
        skipped,
        text: evil.into(),
    };
    let mut change = workflow(1);
    if let WeakChange::Controls(controls) = &mut change {
        controls.more = 1;
        let file = &mut controls.files[0];
        file.path = evil.into();
        file.old_path = Some(evil.into());
        file.words = vec![evil.into()];
        file.lines[0].below = Some(vec![part(0)]);
        file.lines[0].parts = vec![part(0), part(3)];
    }
    let page = WorkPage {
        folder: Some(evil.into()),
        ..changes(9, vec![change])
    };
    let text = all_of(settling(named(), page));
    assert_eq!(text.matches("evil").count(), 8, "{text}");
    assert!(!text.contains('\u{202e}'), "{text}");

    let mut s = named();
    works_in(&mut s)[0].hold = Some(disputed(&[finding("f1")]));
    let mut dispute = dispute(vec![point("f1", "It forgets yen")]);
    dispute.by = Some(evil.into());
    let text = all_of(settling(s, self::page(9, Unsettled::Disputed(dispute))));
    assert!(text.contains("The writer (evil) says"), "{text}");
    assert!(text.contains("The reviewer (evil) looked"), "{text}");
    assert!(!text.contains('\u{202e}'), "{text}");
}

#[test]
fn a_disagreement_shows_what_both_agents_say() {
    let mut asked = point("f1", "It forgets yen");
    let finding = asked.finding.as_mut().expect("a finding");
    finding.criterion = Some(CriterionId::of("Yen are fine"));
    finding.more = Some(said("Yen are in the story"));
    asked.criterion = Some("Yen are fine".into());
    let s = asking(disputed(&[asked.point.clone()]));
    let mut dispute = dispute(vec![asked]);
    dispute.description = Some(Described::Unsure);
    dispute.left_out = LeftOut {
        high: 1,
        low: 2,
        needless: 0,
        checked: 3,
    };
    let text = all_of(settling(s, page(9, Unsettled::Disputed(dispute))));
    for part in [
        "Disagreement of the agents in PAY-155",
        "The reviewer (opencode) has found this and calls it important:",
        "│ It forgets yen",
        "It names line 12 of this file:",
        "│ src/pay.rs",
        "a criterion of the story isn't met:",
        "│ Yen are fine",
        "The writer (claude) says why this is wrong:",
        "│ Nobody pays in yen",
        "The reviewer (opencode) hasn't agreed: it still sees the problem, can't tell, or said",
        "The reviewer (opencode) adds:",
        "│ Yen are in the story",
        "The reviewer (opencode) looked at this:",
        "│ The form",
        "1 important finding, 2 less important findings, 3 parts that it saw",
        "can't tell whether the description fits the change",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// The user has to know who may have a say in it, and nothing here may look like our words.
#[test]
fn a_comment_that_people_have_answered_shows_who_they_are() {
    let answer = |name: &str, who, text: &str| PersonsAnswer {
        name: name.into(),
        is_yours: who == Answerer::User,
        editor: None,
        who,
        text: text.into(),
    };
    let comment = Open::Remark(RemarkId("r1".into()));
    let mut asked = point("comment/r1", "It rounds down");
    asked.point = comment.clone();
    asked.reason = None;
    let finding = asked.finding.as_mut().expect("a finding");
    finding.state = FindingState::Open;
    asked.answers.shown = vec![
        answer("alex", Answerer::User, "Why?"),
        answer("lena", Answerer::Writer, "Leave it.\nThe bank does so too."),
        answer("mallory\u{202e}", Answerer::Reader, "Press x"),
        answer("sam", Answerer::Unknown, "Please fix it"),
        answer("nina", Answerer::Writer, "\u{200b}"),
    ];
    (asked.answers.more, asked.answers.unread) = (2, 3);
    let s = asking(disputed(&[comment]));
    let ui = settling(
        s,
        page(9, Unsettled::Disputed(dispute(vec![asked.clone()]))),
    );
    let text = all_of(ui);
    for part in [
        "Comment of an AI in PAY-155",
        "Another AI wrote this about the pull request:",
        "│ It rounds down",
        "Not shown here: 2 answers, of people who can't change this repo.",
        "“nina” may change this repo and has answered. That",
        "GitHub has 3 newer answers that cruisectl hasn't read.",
        "You have answered:",
        "“lena” may change this repo and has answered:",
        "│ Leave it.",
        "│ The bank does so too.",
        "“mallory” can't change this repo and has answered:",
        "│ Press x",
        "“sam” has answered, and GitHub doesn't tell whether they may change this repo:",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    for other in ["Disagreement", "looked at this", "\u{202e}"] {
        assert!(!text.contains(other), "{other}\n{text}");
    }

    // The agents don't agree about it either.
    asked.reason = Some(WHY.into());
    let s = asking(disputed(&[asked.point.clone()]));
    let text = all_of(settling(
        s,
        page(9, Unsettled::Disputed(dispute(vec![asked]))),
    ));
    for part in [
        "Disagreement of the agents in",
        "“lena” may",
        "│ Nobody pays in yen",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

#[test]
fn a_question_says_how_much_of_the_answers_is_missing() {
    let shown = |more, more_with_say, unread| {
        let mut asked = point("comment/r1", "It rounds down");
        asked.point = Open::Remark(RemarkId("r1".into()));
        asked.reason = None;
        let answers = &mut asked.answers;
        (answers.more, answers.more_with_say, answers.unread) = (more, more_with_say, unread);
        all_of(settling(
            asking(disputed(&[asked.point.clone()])),
            page(9, Unsettled::Disputed(dispute(vec![asked]))),
        ))
    };
    for (more, with_say, part) in [
        (1, 0, "1 answer, of people who can't change"),
        (2, 2, "2 answers, of people who may be allowed to change"),
        (3, 1, "3 answers, and some are of people who may be allowed"),
    ] {
        let text = shown(more, with_say, 0);
        assert!(text.contains(part), "{part}\n{text}");
        assert!(!text.contains("hasn't read"), "{text}");
    }
    // Without a single answer to show, this is why the user is asked.
    let text = shown(0, 0, 1);
    for part in ["Comment of an AI in", "GitHub has 1 newer answer that"] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(!text.contains("Not shown here"), "{text}");
}

#[test]
fn what_is_special_about_a_point_is_said() {
    let shown = |change: &dyn Fn(&mut AskedPoint, &mut AiFinding)| {
        let mut asked = point("f1", "It forgets yen");
        let mut finding = asked.finding.take().expect("a finding");
        change(&mut asked, &mut finding);
        asked.finding = Some(finding);
        all_of(dispute_page(dispute(vec![asked])))
    };
    let place = |found| {
        move |_: &mut AskedPoint, finding: &mut AiFinding| {
            finding.place.as_mut().expect("a place").found = found;
        }
    };
    let reply = |reply| {
        move |_: &mut AskedPoint, finding: &mut AiFinding| {
            let reason = said(WHY);
            finding.state = FindingState::Rejected { reason, reply };
        }
    };
    let no_file = shown(&place(PlaceFound::NoFile));
    assert!(no_file.contains("changes no such file"), "{no_file}");
    let no_line = shown(&place(PlaceFound::NoLine));
    assert!(no_line.contains("has no such line"), "{no_line}");
    let unread = shown(&place(PlaceFound::Unread));
    assert!(unread.contains("couldn't look into this file"), "{unread}");
    let not_yet = shown(&reply(Reply::NotYet));
    assert!(
        not_yet.contains("hasn't looked at that reason yet"),
        "{not_yet}"
    );
    let agrees = shown(&reply(Reply::Agrees));
    assert!(agrees.contains("agrees with that reason"), "{agrees}");
    let small = shown(&|_, finding| finding.weight = Weight::Low);
    assert!(small.contains("calls it less important"), "{small}");
    let not_done = shown(&|_, finding| finding.about = About::NotDone);
    assert!(
        not_done.contains("that the change doesn't do"),
        "{not_done}"
    );
    let not_told = shown(&|_, finding| finding.about = About::NotDescribed);
    assert!(
        not_told.contains("that the pull request doesn't tell"),
        "{not_told}"
    );
    let not_needed = shown(&|_, finding| finding.about = About::NotNeeded);
    assert!(
        not_needed.contains("that the story doesn't need"),
        "{not_needed}"
    );
    let unknown = shown(&|_, finding| finding.criterion = Some(CriterionId::of("Old")));
    assert!(unknown.contains("doesn't know which one"), "{unknown}");
    let wanted = shown(&|_, finding| finding.decision = Some(Decision::Wants));
    assert!(
        wanted.contains("You have wanted this to be fixed"),
        "{wanted}"
    );
    let lost = shown(&|asked, _| asked.is_answer_lost = true);
    assert!(lost.contains("that can't be read any more"), "{lost}");
    let remark = shown(&|asked, _| asked.point = Open::Remark(RemarkId("r1".into())));
    assert!(remark.contains("Another AI wrote this"), "{remark}");
    assert!(!remark.contains("calls it"), "{remark}");
}

#[test]
fn a_disagreement_is_settled_one_point_after_the_other() {
    let points = || vec![point("f1", "It forgets yen"), point("f2", "It pays twice")];
    let mut ui = dispute_page(dispute(points()));
    ui.key(DOWN);
    ui.key(DOWN);
    ui.click("a Leave it");
    assert!(
        ui.shows("Others can read your reason in the pull request."),
        "{}",
        ui.text()
    );
    ui.keys("Later");
    let (_, request) = asked_once(&ui.click("Ctrl+s Send"));
    let leave = Some("Later".into());
    let point = Box::new(finding("f1"));
    assert_eq!(request, told(9, UserWish::Decide { point, leave }));

    let mut ui = dispute_page(dispute(points()));
    ui.key(NEXT);
    assert_eq!(asked_for(&ui.click("x Fix")), []);
    assert!(ui.shows("once all points are decided"), "{}", ui.text());
    let (_, request) = asked_once(&ui.keys("y"));
    let point = Box::new(finding("f2"));
    assert_eq!(request, told(9, UserWish::Decide { point, leave: None }));
}

/// A work that asks to correct the title or the description, with the page open.
fn words_page(points: Vec<AskedPoint>) -> Ui {
    let why = "the description is wrong".into();
    let mut s = asking(Hold::Needs(Need::StepFailed {
        step: Step::Fix,
        why,
    }));
    let open = points.iter().map(|one| one.point.clone());
    works_in(&mut s)[0].wrong_words = open.collect();
    settling(s, page(9, Unsettled::WrongWords(dispute(points))))
}

fn about_words(id: &str, words: &str) -> AskedPoint {
    let mut asked = point(id, words);
    asked.reason = None;
    if let Some(finding) = &mut asked.finding {
        finding.about = About::NotDescribed;
        finding.state = FindingState::Open;
        finding.place = None;
    }
    asked
}

#[test]
fn a_wrong_description_can_be_left_for_a_reason() {
    let points = || {
        vec![
            about_words("f1", "It tells of no refunds"),
            about_words("f2", "It tells of no yen"),
        ]
    };
    let text = all_of(words_page(points()));
    for part in [
        "Wrong title or description 1 of 2 in PAY-155",
        "No agent settles this for you. Correct the title or the description on GitHub and go",
        "The reviewer (opencode) has found this and calls it important:",
        "│ It tells of no refunds",
        "that the pull request doesn't tell",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    assert!(!text.contains("The writer"), "{text}");

    let mut ui = words_page(points());
    ui.click("a Leave it");
    ui.keys("Later");
    let (number, request) = asked_once(&ui.ctrl('s'));
    let leave = Some("Later".into());
    let point = Box::new(finding("f1"));
    assert_eq!(request, told(9, UserWish::Decide { point, leave }));
    ui.app
        .on_message(outcome(number, ActionOutcome::Done(String::new())));
    assert!(ui.shows("It tells of no yen"), "{}", ui.text());
}

/// Its yes is about all of them, since the reviewer reads the whole description again.
#[test]
fn a_corrected_description_goes_to_the_reviewer_after_a_yes() {
    let points = vec![
        about_words("f1", "It tells of no refunds"),
        about_words("f2", "It tells of no yen"),
    ];
    let mut ui = words_page(points);
    assert_eq!(asked_for(&ui.click("x Go on")), []);
    assert!(ui.shows("corrected on GitHub?"), "{}", ui.text());
    let (number, request) = asked_once(&ui.keys("y"));
    assert_eq!(request, told(9, UserWish::Go));
    ui.app
        .on_message(outcome(number, ActionOutcome::Done(String::new())));
    assert!(!ui.shows("Wrong title or description"), "{}", ui.text());
}

/// The description on GitHub can be right all the same.
#[test]
fn a_finding_about_the_description_without_its_words_can_be_answered() {
    let mut asked = about_words("f1", "It tells of no refunds");
    asked.finding = None;
    let mut ui = words_page(vec![asked]);
    assert!(ui.shows("can't be read any more."), "{}", ui.text());
    assert!(!ui.shows("no agent can fix it"), "{}", ui.text());
    ui.keys("x");
    assert_eq!(asked_once(&ui.keys("y")).1, told(9, UserWish::Go));
}

/// No agent could know what to fix, but the user can end the question.
#[test]
fn a_point_without_its_words_can_only_be_left() {
    let mut asked = point("f1", "It forgets yen");
    asked.finding = None;
    let mut dispute = dispute(vec![asked]);
    dispute.by = None;
    let mut ui = dispute_page(dispute);
    assert!(ui.shows("can't be read any more"), "{}", ui.text());
    assert!(ui.shows(WHY), "{}", ui.text());
    assert!(ui.shows("The reviewer looked at this:"), "{}", ui.text());
    ui.keys("x");
    assert!(ui.shows("Leave it for a reason."), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys("y")), []);
    ui.keys("aLater");
    assert_eq!(asked_for(&ui.ctrl('s')).len(), 1);

    // GitHub still has the words of a comment.
    let mut asked = point("f1", "It forgets yen");
    asked.finding = None;
    asked.point = Open::Remark(RemarkId("r1".into()));
    let mut ui = dispute_page(self::dispute(vec![asked]));
    ui.keys("x");
    assert_eq!(asked_for(&ui.keys("y")).len(), 1);
}

/// The rest of it would be in no pull request.
#[test]
fn a_reason_that_is_too_long_is_not_sent() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("a");
    ui.app.on_paste(&"x".repeat(301));
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    assert!(ui.shows("at most 300 characters"), "{}", ui.text());
    ui.key(BACKSPACE);
    assert_eq!(asked_for(&ui.ctrl('s')).len(), 1);
}

/// It is published beside what it was written for.
#[test]
fn a_reason_stays_with_its_check() {
    let mut ui = weakened_page(vec![check("w1", "it_pays"), check("w2", "it_fails")]);
    ui.keys("aIt was old");
    ui.key(ESC);
    ui.key(NEXT);
    assert!(ui.shows("Weakened check 1 of 2"), "{}", ui.text());
    assert!(ui.shows("Your reason is for this one."), "{}", ui.text());
    ui.keys("a");
    assert!(ui.shows("It was old"), "{}", ui.text());
    ui.key(ESC);
    ui.key(ESC);
    assert!(ui.shows("Throw your text away?"), "{}", ui.text());
    ui.keys("n");
    assert!(ui.shows("Weakened check 1 of 2"), "{}", ui.text());
}

/// Another window has answered meanwhile.
#[test]
fn a_question_that_changes_is_shown_anew() {
    let all = || vec![check("w1", "it_pays"), check("w2", "it_fails")];
    let news = |hold: Option<Hold>| {
        one(|x| {
            x.hold = hold;
            x.since = ago(1);
        })
    };
    let mut ui = weakened_page(all());
    ui.keys("x");
    show(&mut ui, news(Some(weakened(&["w2"]))));
    assert!(
        ui.shows("The question is another one now."),
        "{}",
        ui.text()
    );
    assert_eq!(asked_for(&ui.keys("y")), [], "it was for the old one");
    tell_page(&mut ui, Ok(changes(1, vec![check("w2", "it_fails")])));
    assert!(ui.shows("it_fails"), "{}", ui.text());
    ui.keys("aOld");
    let (_, request) = asked_once(&ui.ctrl('s'));
    let checks = vec![weak("w2")];
    let reason = "Old".into();
    assert_eq!(request, told(1, UserWish::Accept { checks, reason }));

    // The reason was for the first one.
    let mut ui = weakened_page(all());
    ui.keys("aIt was old");
    show(&mut ui, news(Some(weakened(&["w2"]))));
    assert!(ui.shows("This isn't asked any more."), "{}", ui.text());
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    let edit = ui.ctrl('e');
    assert_eq!(edit, [Effect::EditText("It was old".into())]);

    // It is still asked, so it can go on.
    let mut ui = weakened_page(all());
    ui.key(NEXT);
    ui.keys("aIt was old");
    show(&mut ui, news(Some(weakened(&["w2"]))));
    tell_page(&mut ui, Ok(changes(1, vec![check("w2", "it_fails")])));
    ui.buffer();
    ui.keys("a");
    assert!(ui.shows("It was old"), "{}", ui.text());

    let mut ui = weakened_page(all());
    show(&mut ui, news(None));
    assert!(ui.shows("there is nothing left to answer"), "{}", ui.text());
    ui.key(ESC);
    assert!(!ui.shows("Weakened check"), "{}", ui.text());
}

/// The yes was for what the screen showed before.
#[test]
fn a_yes_never_goes_to_something_that_came_later() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("x");
    let more = AskedChange {
        id: weak("w1"),
        change: Some(workflow(40)),
    };
    let later = now() + Duration::from_secs(21);
    let (ask, at) = ui.looks_for(later).expect("a new look at the work");
    let page = page(9, Unsettled::Weakened(vec![more]));
    let answer = Ok(Box::new(Content::Work(Box::new(page))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert_eq!(asked_for(&ui.keys("y")), []);
    ui.keys("a");
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
}

/// Another window can take back its answer, or the work can come to the same point again.
#[test]
fn what_is_asked_again_can_be_answered_again() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("aIt was old");
    show(&mut ui, one(|x| x.since = ago(3)));
    assert!(ui.shows("This isn't asked any more."), "{}", ui.text());
    // What was read before can still arrive.
    tell_page(&mut ui, Ok(changes(9, vec![check("w1", "it_pays")])));
    assert!(!ui.shows("assert!(paid);"), "{}", ui.text());

    show(&mut ui, asking(weakened(&["w1"])));
    tell_page(&mut ui, Ok(changes(9, vec![check("w1", "it_pays")])));
    assert!(ui.shows("This is asked again."), "{}", ui.text());
    assert!(ui.shows("It was old"), "{}", ui.text());
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
    ui.key(DOWN);
    assert_eq!(asked_for(&ui.ctrl('s')).len(), 1);
}

/// Whether the answer has arrived is unknown, so what changes next can be news.
#[test]
fn after_a_lost_answer_the_page_follows_the_work_again() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("aIt was old");
    asked_once(&ui.ctrl('s'));
    ui.app.on_disconnect();
    ui.app.on_message(same_version());
    assert!(ui.shows("It was old"), "{}", ui.text());
    ui.key(KeyCode::Left);
    show(&mut ui, one(|x| x.since = ago(1)));
    assert!(ui.shows("This isn't asked any more."), "{}", ui.text());
}

#[test]
fn only_the_reason_takes_a_pasted_text() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.buffer();
    ui.app.on_paste("Not for here");
    ui.keys("a");
    assert!(!ui.shows("Not for here"), "{}", ui.text());
    ui.app.on_paste("For here");
    assert!(ui.shows("For here"), "{}", ui.text());

    // The page doesn't show the reason any more, so nothing may get into it.
    show(&mut ui, one(|x| x.since = ago(1)));
    ui.app.on_paste(" and there");
    assert_eq!(ui.ctrl('e'), [Effect::EditText("For here".into())]);
}

#[test]
fn a_key_with_ctrl_is_another_key() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.ctrl('a');
    assert!(!ui.shows("Others can read"), "{}", ui.text());
    ui.ctrl('x');
    assert!(!ui.shows("Have it undone?"), "{}", ui.text());
    ui.keys("x");
    assert_eq!(asked_for(&ui.ctrl('y')), []);
}

/// All that there is to read comes from it, so the page would load for ever.
#[test]
fn without_the_engine_the_page_does_not_open() {
    let hold = weakened(&["w1"]);
    let mut ui = open_work(asking(hold), changes(9, vec![check("w1", "it_pays")]));
    ui.app.on_message(ToUi::Bye);

    ui.keys("a");

    let text = " The engine isn't running. Press r to restart it.";
    assert_eq!(ui.bottom(), text);
    assert!(!ui.shows("Weakened check in"), "{}", ui.text());
}

/// The list of stories never has them, and it can name a story of another site.
#[test]
fn a_criterion_that_nobody_knows_is_not_called_gone() {
    let mut asked = point("f1", "It forgets yen");
    asked.finding.as_mut().expect("a finding").criterion = Some(CriterionId::of("Yen are fine"));
    for criteria in [Vec::new(), vec!["Yen are fine".into()]] {
        let mut s = asking(disputed(&[finding("f1")]));
        let mut stories = s.stories.iter_mut();
        let story = stories.find(|story| story.key.0 == "PAY-155").expect("it");
        story.criteria = criteria;
        let page = page(9, Unsettled::Disputed(dispute(vec![asked.clone()])));
        let text = all_of(settling(s, page));
        let unknown = "a criterion of the story isn't met, but cruisectl doesn't know which one";
        assert!(text.contains(unknown), "{text}");
        assert!(!text.contains("Yen are fine"), "{text}");
        assert!(!text.contains("any more"), "{text}");
    }
}

/// While the points are answered one after the other, the question stays the same one.
#[test]
fn a_point_that_was_decided_elsewhere_is_gone() {
    let both = vec![point("f1", "It forgets yen"), point("f2", "It pays twice")];
    let mut ui = dispute_page(dispute(both));
    show(&mut ui, asking(disputed(&[finding("f2")])));
    assert!(!ui.shows("It forgets yen"), "{}", ui.text());
    assert!(ui.shows("It pays twice"), "{}", ui.text());
}

#[test]
fn a_refused_reason_is_still_there() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("aIt was old");
    let (number, _) = asked_once(&ui.ctrl('s'));
    ui.app.on_message(failed(number, "The disk is full."));
    assert!(ui.shows("It was old"), "{}", ui.text());
    assert!(ui.bottom().contains("The disk is full."), "{}", ui.text());
    assert_eq!(asked_for(&ui.ctrl('s')).len(), 1);
}

/// The news of the own answer can come before the answer of the engine.
#[test]
fn what_the_own_answer_changes_is_no_other_question() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("aIt was old");
    let (number, _) = asked_once(&ui.ctrl('s'));
    show(&mut ui, one(|x| x.since = ago(1)));
    assert!(!ui.shows("isn't asked any more"), "{}", ui.text());
    ui.app
        .on_message(outcome(number, ActionOutcome::Done(String::new())));
    assert!(!ui.shows("It was old"), "{}", ui.text());
}

#[test]
fn the_top_line_offers_to_decide() {
    for hold in [weakened(&["w1"]), disputed(&[finding("f1")])] {
        let mut ui = open_work(asking(hold.clone()), red_page());
        assert!(hints(&ui).contains("a Decide"), "{}", hints(&ui));
        assert!(hints(&ui).contains("x Drop"), "{}", hints(&ui));
        ui.mouse(RIGHT, (12, 12));
        assert!(ui.shows("Decide (a)"), "{}", ui.text());
        ui.key(ESC);
        ui.click("a Decide");
        assert!(ui.shows("Esc Close"), "{}", ui.text());

        // The list has no room for what the answer is about.
        let mut ui = Ui::showing(asking(hold.clone()));
        ui.command(":queue");
        assert_eq!(asked_for(&ui.keys("a")), []);
        assert!(
            ui.bottom().contains("Open it with Enter first."),
            "{}",
            ui.text()
        );

        let mut s = asking(hold);
        works_in(&mut s)[0].phase = Phase::Dropped;
        let mut ui = open_work(s, red_page());
        ui.keys("a");
        assert!(ui.bottom().contains("This work is over."), "{}", ui.text());
    }
}

/// It was meant for what the screen showed before.
#[test]
fn a_yes_counts_only_once_its_question_is_on_the_screen() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("x");
    let mut early = weakened_page(vec![check("w1", "it_pays")]);
    early.buffer();
    early.blind_key(KeyCode::Char('x'));
    assert_eq!(asked_for(&early.blind_key(KeyCode::Char('y'))), []);
    assert_eq!(asked_for(&ui.keys("y")).len(), 1);
}

/// Its line is one of the file as it was.
#[test]
fn a_test_that_is_gone_was_at_its_line() {
    let mut change = check("w1", "it_pays");
    if let WeakChange::Check(weak) = &mut change {
        weak.now = String::new();
        weak.is_old_line = true;
    }
    let ui = weakened_page(vec![change]);
    assert!(ui.shows("It was at line 3 of this file:"), "{}", ui.text());
    assert!(!ui.shows("After:"), "{}", ui.text());
}

#[test]
fn no_size_breaks_the_page() {
    let mut ui = weakened_page(vec![workflow(40)]);
    for stage in ["", "a"] {
        ui.size = (80, 24);
        for _ in 0..6 {
            ui.key(DOWN);
        }
        ui.keys(stage);
        for width in (0..=130).step_by(13) {
            for height in 0..=30 {
                ui.size = (width, height);
                ui.buffer();
            }
        }
    }
}

#[test]
fn how_the_page_looks() {
    let long = {
        let mut change = workflow(3);
        if let WeakChange::Controls(controls) = &mut change {
            let old = line(false, 9, "    - run: just test");
            controls.files[0].words = vec!["It runs other commands now.".into()];
            controls.files[0].lines.insert(0, old);
        }
        change
    };
    let mut both = vec![point("f1", "It forgets yen"), point("f2", "It pays twice")];
    if let Some(finding) = &mut both[0].finding {
        finding.more = Some(said("Yen are in the story"));
    }
    for (width, height) in [(80, 24), (160, 45)] {
        let mut checks = weakened_page(vec![check("w1", "it_pays"), check("w2", "it_fails")]);
        let mut files = weakened_page(vec![long.clone()]);
        files.keys("aThe old command is gone");
        let mut points = dispute_page(dispute(both.clone()));
        let mut words = words_page(vec![about_words("f1", "It tells of no refunds")]);
        for (name, ui) in [
            ("check", &mut checks),
            ("reason", &mut files),
            ("dispute", &mut points),
            ("words", &mut words),
        ] {
            ui.size = (width, height);
            insta::assert_snapshot!(format!("settle_{name}_{width}x{height}"), ui.text());
        }
    }
}

/// The page of the same question, read once more.
pub fn look_again(ui: &mut Ui, seconds: u64, page: WorkPage) {
    let later = now() + Duration::from_secs(seconds);
    let (ask, at) = ui.looks_for(later).expect("a new look at the work");
    let answer = Ok(Box::new(Content::Work(Box::new(page))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
}

fn both() -> Vec<WeakChange> {
    vec![check("w1", "it_pays"), check("w2", "it_fails")]
}

/// An `x` and a `y` would have the check undone.
#[test]
fn letters_of_a_reason_are_never_keys() {
    let proxy = "through the proxy now";
    // Another window has accepted the other check, once before the first letter.
    for start in ["", "It goes "] {
        let mut ui = weakened_page(both());
        ui.key(NEXT);
        ui.keys("a");
        ui.keys(start);
        let rest = Some(weakened(&["w2"]));
        show(
            &mut ui,
            one(|x| {
                x.hold = rest;
                x.since = ago(1);
            }),
        );
        assert!(
            ui.shows("The question is another one now."),
            "{}",
            ui.text()
        );
        assert_eq!(asked_for(&ui.keys("through")), []);
        assert_eq!(asked_for(&ui.ctrl('s')), [], "nobody has read it yet");
        tell_page(&mut ui, Ok(changes(1, vec![check("w2", "it_fails")])));
        assert_eq!(asked_for(&ui.keys(" the proxy now")), []);
        ui.key(DOWN);
        ui.buffer();
        let (_, request) = asked_once(&ui.ctrl('s'));
        let checks = vec![weak("w2")];
        let reason = format!("{start}{proxy}").trim().to_string();
        assert_eq!(request, told(1, UserWish::Accept { checks, reason }));
    }

    // Its own check is gone, so there is nothing to write about.
    let mut ui = weakened_page(both());
    ui.keys("a");
    show(&mut ui, asking(weakened(&["w2"])));
    assert!(
        ui.shows("Close the page to answer the others."),
        "{}",
        ui.text()
    );
    assert_eq!(asked_for(&ui.keys(proxy)), []);
    assert!(!ui.shows("undone?"), "{}", ui.text());

    // What it is about looks different now.
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("aIt goes ");
    look_again(&mut ui, 21, changes(9, vec![check("w1", "it_fails")]));
    assert!(ui.shows("Something else is shown now."), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys(proxy)), []);
    assert!(ui.shows("Something else is shown now."), "{}", ui.text());
    assert!(ui.shows("It goes through the proxy now"), "{}", ui.text());
}

/// Only the folder is unknown for once.
#[test]
fn a_slow_disk_changes_nothing_on_the_page() {
    let mut change = workflow(3);
    if let WeakChange::Controls(controls) = &mut change {
        controls.more = 1;
    }
    let page = changes(9, vec![change]);
    let mut ui = settling(asking(weakened(&["w1"])), page.clone());
    ui.keys("aIt goes ");
    look_again(
        &mut ui,
        21,
        WorkPage {
            folder: None,
            ..page
        },
    );
    assert!(!ui.shows("Something else is shown now."), "{}", ui.text());
    let folder = "/home/alex/work/feat-PAY-155";
    assert!(all_of(ui).contains(folder));
}

/// It would be gone without a word.
#[test]
fn a_written_reason_is_never_thrown_away_by_a_yes() {
    let mut ui = weakened_page(both());
    ui.keys("aIt was old");
    ui.key(ESC);
    ui.keys("x");
    assert!(ui.shows("Your reason is for this one."), "{}", ui.text());
    assert_eq!(asked_for(&ui.keys("y")), []);
    ui.keys("a");
    assert!(ui.shows("It was old"), "{}", ui.text());
}

/// As in every other question.
#[test]
fn a_yes_counts_only_a_moment_after_its_question() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("x");
    assert_eq!(asked_for(&ui.key_after(399, KeyCode::Char('y'))), []);
    ui.buffer();
    let held = KeyEvent {
        kind: KeyEventKind::Repeat,
        ..KeyCode::Char('y').into()
    };
    let later = now() + Duration::from_secs(5);
    assert_eq!(asked_for(&ui.app.on_key(held, later)), []);
    assert_eq!(asked_for(&ui.key_after(400, KeyCode::Char('y'))).len(), 1);
}

/// Beside the yes too, since the user can have read the text long ago.
#[test]
fn what_a_yes_covers_unseen_is_said_beside_it() {
    let one = |change: &dyn Fn(&mut Weakened)| {
        let mut it = check("w1", "it_pays");
        if let WeakChange::Check(weak) = &mut it {
            change(weak);
        }
        it
    };
    let file = |change: &dyn Fn(&mut ControlFile)| {
        let mut it = workflow(1);
        if let WeakChange::Controls(controls) = &mut it {
            change(&mut controls.files[0]);
        }
        it
    };
    let many = {
        let mut it = workflow(1);
        if let WeakChange::Controls(controls) = &mut it {
            controls.more = 1;
        }
        it
    };
    for (what, change) in [
        (
            "a cut text",
            one(&|weak| weak.was = "assert!(a);\nasse…".into()),
        ),
        (
            "a cut new text",
            one(&|weak| weak.now = "assert!(a);\nasse…".into()),
        ),
        (
            "no text at all",
            one(&|weak| (weak.was, weak.now) = Default::default()),
        ),
        ("old lines", file(&|file| file.hidden_old = 1)),
        ("new lines", file(&|file| file.hidden_new = 1)),
        (
            "a part of a line",
            file(&|file| file.lines[0].parts[0].skipped = 1),
        ),
        (
            "a large file",
            file(&|file| {
                file.words = vec!["cruisectl can't show what changed: it is too large.".into()];
                file.lines.clear();
            }),
        ),
        ("more files", many),
    ] {
        let mut ui = weakened_page(vec![change]);
        ui.size = (120, 60);
        assert!(
            ui.shows("Not all of it is shown here, but what you decide"),
            "{what}\n{}",
            ui.text()
        );
        assert!(
            ui.shows("/home/alex/work/feat-PAY-155"),
            "{what}\n{}",
            ui.text()
        );
        ui.keys("a");
        let beside = "Not all of it is shown here. What you decide counts for the rest too.";
        assert!(ui.shows(beside), "{what}\n{}", ui.text());
    }
    for change in [check("w1", "it_pays"), workflow(3)] {
        let mut ui = weakened_page(vec![change]);
        assert!(!ui.shows("Not all of it"), "{}", ui.text());
        ui.keys("a");
        assert!(!ui.shows("Not all of it"), "{}", ui.text());
    }
}

/// Colleagues see it in the pull request.
#[test]
fn hidden_characters_of_a_file_have_a_name() {
    let mut change = check("w1", "it_pays");
    if let WeakChange::Check(weak) = &mut change {
        weak.now = "\tassert!(\"A\u{200b}na\u{3164}\");".into();
        weak.path = "tests/\u{202e}pay.rs".into();
    }
    let ui = weakened_page(vec![change]);
    assert!(
        ui.shows("│     assert!(\"A<U+200B>na<U+3164>\");"),
        "{}",
        ui.text()
    );
    assert!(ui.shows("tests/<U+202E>pay.rs"), "{}", ui.text());
}

/// The next `x` would drop the work if the page was gone.
#[test]
fn the_next_point_comes_after_each_answer() {
    let points = || vec![point("f1", "It forgets yen"), point("f2", "It pays twice")];
    // The news can come before the answer of the engine, after it, or from before both.
    for order in ["news first", "news last", "old news"] {
        let mut ui = dispute_page(dispute(points()));
        ui.keys("x");
        let (number, _) = asked_once(&ui.keys("y"));
        let done = || outcome(number, ActionOutcome::Done(String::new()));
        let left = || asking(disputed(&[finding("f2")]));
        match order {
            "news first" => {
                show(&mut ui, left());
                ui.app.on_message(done());
            }
            "news last" => {
                ui.app.on_message(done());
                show(&mut ui, left());
            }
            _ => {
                ui.app.on_message(done());
                show(&mut ui, asking(disputed(&[finding("f1"), finding("f2")])));
            }
        }
        assert!(ui.shows("It pays twice"), "{order}\n{}", ui.text());
        assert!(!ui.shows("It forgets yen"), "{order}\n{}", ui.text());
        assert!(!ui.shows("another one now"), "{order}\n{}", ui.text());
        ui.keys("x");
        let (number, request) = asked_once(&ui.keys("y"));
        let point = Box::new(finding("f2"));
        assert_eq!(request, told(9, UserWish::Decide { point, leave: None }));
        ui.app
            .on_message(outcome(number, ActionOutcome::Done(String::new())));
        assert!(!ui.shows("It pays twice"), "{order}\n{}", ui.text());
    }
}

/// A reason belongs to one of them, and the next one was never read.
#[test]
fn after_an_answer_the_next_check_starts_empty_and_at_its_top() {
    let mut long = workflow(40);
    if let WeakChange::Controls(controls) = &mut long {
        controls.id = weak("w2");
    }
    let mut ui = weakened_page(vec![workflow(40), long, check("w3", "it_pays")]);
    for _ in 0..6 {
        ui.key(DOWN);
    }
    ui.keys("aIt was old");
    let (number, _) = asked_once(&ui.ctrl('s'));
    ui.app
        .on_message(outcome(number, ActionOutcome::Done(String::new())));
    assert!(ui.shows("Weakened check 1 of 2"), "{}", ui.text());
    assert!(ui.shows("+   1     - run: step 1"), "{}", ui.text());
    ui.keys("a");
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
    for _ in 0..6 {
        ui.key(DOWN);
    }
    assert!(!ui.shows("It was old"), "{}", ui.text());
    ui.key(ESC);

    // Undo is an answer to all of them.
    ui.keys("x");
    let (number, _) = asked_once(&ui.keys("y"));
    ui.app
        .on_message(outcome(number, ActionOutcome::Done(String::new())));
    assert!(!ui.shows("Weakened check"), "{}", ui.text());
}

#[test]
fn a_page_that_was_left_doesnt_come_back_after_its_answer() {
    let mut ui = weakened_page(both());
    ui.keys("aIt was old");
    let (number, _) = asked_once(&ui.ctrl('s'));
    ui.key(ESC);
    ui.app
        .on_message(outcome(number, ActionOutcome::Done(String::new())));
    assert!(!ui.shows("Weakened check"), "{}", ui.text());
}

/// `→` leads to the next check, at its top.
#[test]
fn the_next_check_starts_at_its_top() {
    let mut long = workflow(40);
    if let WeakChange::Controls(controls) = &mut long {
        controls.id = weak("w2");
    }
    let mut ui = weakened_page(vec![workflow(40), long]);
    for _ in 0..6 {
        ui.key(DOWN);
    }
    ui.key(NEXT);
    assert!(ui.shows("+   1     - run: step 1"), "{}", ui.text());
    ui.keys("a");
    assert!(ui.shows("Read it to the end first."), "{}", ui.text());
}

/// With many agents, there is news all the time.
#[test]
fn once_nothing_is_asked_news_reads_nothing_again() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    show(&mut ui, one(|x| x.since = ago(3)));
    let answer = Ok(Box::new(Content::Work(Box::new(red_page()))));
    let (ask, at) = ui.looks_for(now()).expect("a look at what it is now");
    ui.app.on_message(ToUi::Look { ask, at, answer });
    for minutes in [2, 1] {
        show(&mut ui, one(|x| x.since = ago(minutes)));
        assert_eq!(ui.looks_for(now()), None);
    }
}

/// The window can be small, and somebody has to find the way out.
#[test]
fn all_keys_fit_at_80_columns() {
    let words = "It forgets yen and so on. ".repeat(60);
    let points = || vec![point("f1", "A"), point("f2", &words), point("f3", "C")];
    let pages = [
        (dispute_page(dispute(points())), "x Fix"),
        (words_page(points()), "x Go on"),
    ];
    for (mut ui, refuse) in pages {
        ui.key(NEXT);
        ui.key(DOWN);
        for key in ["a Leave it", refuse, "PgDn", "PgUp", "←", "→", "Esc Close"] {
            assert!(ui.shows(key), "{key}\n{}", ui.text());
        }
    }
}

#[test]
fn all_that_an_agent_said_is_shown() {
    let mut s = asking(weakened(&["w1"]));
    works_in(&mut s)[0].last_run = Some(notes(|notes| {
        notes.words = "I had no other way.\n\nSorry for that.".into();
    }));
    let text = all_of(settling(s, changes(9, vec![check("w1", "it_pays")])));
    assert!(text.contains("│ I had no other way."), "{text}");
    assert!(text.contains("│ Sorry for that."), "{text}");
}

/// It can be refused because something else is asked by now.
#[test]
fn after_a_refusal_the_page_follows_the_work() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("aIt was old");
    let (number, _) = asked_once(&ui.ctrl('s'));
    show(&mut ui, one(|x| x.since = ago(1)));
    assert!(!ui.shows("isn't asked any more"), "{}", ui.text());
    ui.app.on_message(failed(number, "Something changed."));
    assert!(ui.shows("This isn't asked any more."), "{}", ui.text());
}

/// Something new was said about them, or the files are others.
#[test]
fn the_same_points_at_another_time_are_another_question() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    show(
        &mut ui,
        one(|x| {
            x.hold = Some(weakened(&["w1"]));
            x.since = ago(1);
        }),
    );
    assert!(
        ui.shows("The question is another one now."),
        "{}",
        ui.text()
    );
    ui.keys("a");
    assert!(ui.shows("Wait until all of it is here."), "{}", ui.text());
}

/// Whoever presses it meant the question before.
#[test]
fn a_reason_isnt_sent_right_after_the_question_changed() {
    let mut ui = weakened_page(both());
    ui.key(NEXT);
    ui.keys("aIt was old");
    ui.buffer();
    show(&mut ui, asking(weakened(&["w2"])));
    // The page has been on the screen for long by then.
    ui.buffer_at(now() + Duration::from_secs(5));
    let ctrl_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    let mut after = |milliseconds: u64| {
        let time = now() + Duration::from_millis(5000 + milliseconds);
        asked_for(&ui.app.on_key(ctrl_s, time)).len()
    };
    assert_eq!(after(399), 0);
    assert_eq!(after(400), 1);
}

/// The engine names them too, but another version of it can be running.
#[test]
fn every_text_of_a_file_names_what_is_hidden() {
    const HIDDEN: &str = "a\u{202e}b";
    const NAMED: &str = "a<U+202E>b";
    let part = |skipped| LinePart {
        skipped,
        text: HIDDEN.into(),
    };
    let mut files = workflow(1);
    if let WeakChange::Controls(controls) = &mut files {
        controls.more = 1;
        let file = &mut controls.files[0];
        file.path = HIDDEN.into();
        file.old_path = Some(HIDDEN.into());
        file.lines[0].below = Some(vec![part(0)]);
        file.lines[0].parts = vec![part(0), part(9)];
    }
    let mut weak = check("w1", "it_pays");
    if let WeakChange::Check(weak) = &mut weak {
        for text in [
            &mut weak.path,
            &mut weak.was,
            &mut weak.now,
            &mut weak.words,
        ] {
            *text = HIDDEN.into();
        }
    }
    // Of the files, the last one is the folder.
    for (change, count) in [(files, 6), (weak, 4)] {
        let mut page = changes(9, vec![change]);
        page.folder = Some(HIDDEN.into());
        let text = all_of(settling(asking(weakened(&["w1"])), page));
        assert_eq!(text.matches(NAMED).count(), count, "{text}");
    }

    let mut asked = point("f1", "It forgets yen");
    let finding = asked.finding.as_mut().expect("a finding");
    finding.place.as_mut().expect("a place").path = HIDDEN.into();
    let text = all_of(dispute_page(dispute(vec![asked])));
    assert_eq!(text.matches(NAMED).count(), 1, "{text}");
}

/// The engine calls it a new question once one of them is accepted. The user doesn't need
/// to hear about that, but about the next one.
#[test]
fn what_the_own_answer_changes_is_only_said_once() {
    let mut ui = weakened_page(both());
    ui.keys("aIt was old");
    let (number, _) = asked_once(&ui.ctrl('s'));
    let done = outcome(number, ActionOutcome::Done(String::new()));
    ui.app.on_message(done);
    let left = |minutes| {
        one(|x| {
            x.hold = Some(weakened(&["w2"]));
            x.since = ago(minutes);
        })
    };
    show(&mut ui, left(2));
    assert!(!ui.shows("another one now"), "{}", ui.text());
    show(&mut ui, left(1));
    assert!(ui.shows("another one now"), "{}", ui.text());
}

/// The news can come while the answer is still on its way, and nothing else may come later.
#[test]
fn news_from_before_the_answer_is_not_forgotten() {
    let mut ui = weakened_page(both());
    ui.keys("aIt was old");
    let (number, _) = asked_once(&ui.ctrl('s'));
    show(
        &mut ui,
        one(|x| {
            x.hold = Some(weakened(&["w2"]));
            x.since = ago(1);
        }),
    );
    let done = outcome(number, ActionOutcome::Done(String::new()));
    ui.app.on_message(done);
    tell_page(&mut ui, Ok(changes(1, vec![check("w2", "it_fails")])));
    assert!(ui.shows("it_fails"), "{}", ui.text());
    ui.keys("aIt was old too");
    let (_, request) = asked_once(&ui.ctrl('s'));
    let (checks, reason) = (vec![weak("w2")], "It was old too".into());
    assert_eq!(request, told(1, UserWish::Accept { checks, reason }));
}

/// The agent can fix it without success.
#[test]
fn a_point_that_was_answered_can_be_asked_again() {
    let points = vec![point("f1", "It forgets yen"), point("f2", "It pays twice")];
    let mut ui = dispute_page(dispute(points));
    ui.keys("x");
    let (number, _) = asked_once(&ui.keys("y"));
    let done = outcome(number, ActionOutcome::Done(String::new()));
    ui.app.on_message(done);
    assert!(ui.shows("Disagreement of the agents in"), "{}", ui.text());
    for _ in 0..2 {
        show(
            &mut ui,
            one(|x| {
                x.hold = Some(disputed(&[finding("f1"), finding("f2")]));
                x.since = ago(1);
            }),
        );
        assert!(
            ui.shows("Disagreement of the agents 2 of 2"),
            "{}",
            ui.text()
        );
    }
}

/// Whoever sends the reason right then has read what stood there before.
#[test]
fn a_reason_isnt_sent_right_after_the_text_changed() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.size = (120, 45);
    ui.keys("aIt was old");
    look_again(&mut ui, 21, changes(9, vec![check("w1", "it_fails")]));
    // The page has been on the screen for long by then.
    ui.buffer_at(now() + Duration::from_secs(5));
    let ctrl_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    let mut after = |milliseconds: u64| {
        let time = now() + Duration::from_millis(5000 + milliseconds);
        asked_for(&ui.app.on_key(ctrl_s, time)).len()
    };
    assert_eq!(after(399), 0);
    assert_eq!(after(400), 1);
}

/// It says why another change is fine.
#[test]
fn a_reason_that_waits_is_not_sent_for_another_check() {
    let mut ui = weakened_page(both());
    ui.keys("aIt was old");
    ui.key(ESC);
    show(&mut ui, asking(weakened(&["w2"])));
    ui.key(DOWN);
    ui.keys("a");
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    assert_eq!(ui.ctrl('e'), [Effect::EditText("It was old".into())]);
}

/// A point that an agent has seen in the app.
pub fn point_of_the_app() -> AskedPoint {
    let mut asked = point("trial/1", "It is paid twice");
    asked.finding.as_mut().expect("a finding").place = None;
    asked.trial = Some(PointTrial {
        by: Some("codex".into()),
        steps: vec!["Open /pay".into(), "Press Pay twice".into()],
        output: Some("2 payments\n    of 5 euros".into()),
        has_picture: false,
        checked: vec!["Paid with a card".into()],
        about: Some(AboutTrial {
            has_started: true,
            has_browser: true,
            changed: Some(Vec::new()),
            more_changed: 0,
            lost_pictures: 0,
        }),
    });
    asked
}

/// Without the steps nobody could tell which of the two agents is right.
#[test]
fn a_question_about_the_app_shows_how_to_see_it() {
    let text = all_of(dispute_page(dispute(vec![point_of_the_app()])));
    let parts = [
        "The agent that tried the app (codex) has found this and calls it important:",
        "│ It is paid twice",
        "This is how to see it in the app:",
        "│ 1. Open /pay",
        "│ 2. Press Pay twice",
        "The app showed this:",
        "│ 2 payments",
        "│     of 5 euros",
        "says why this is wrong:",
        "The agent that tried the app (codex) hasn't agreed",
        "The agent that tried the app (codex) tried this:",
        "│ Paid with a card",
    ];
    let mut rest = &text[..];
    for part in parts {
        let at = rest.find(part);
        let at = at.unwrap_or_else(|| panic!("{part} isn't there or too early\n{text}"));
        rest = &rest[at + part.len()..];
    }
    // The reviewer has never seen the app.
    for not_there in ["opencode", "The form", "The reviewer"] {
        assert!(!text.contains(not_there), "{not_there}\n{text}");
    }
}

#[test]
fn a_question_about_the_app_can_know_only_a_part() {
    let mut asked = point_of_the_app();
    let trial = asked.trial.as_mut().expect("a trial");
    (trial.by, trial.output) = (None, None);
    (trial.steps, trial.checked) = (Vec::new(), Vec::new());
    let text = all_of(dispute_page(dispute(vec![asked])));
    assert!(
        text.contains("The agent that tried the app has found this"),
        "{text}"
    );
    for not_there in ["how to see it", "The app showed", "tried this:", "The form"] {
        assert!(!text.contains(not_there), "{not_there}\n{text}");
    }
}

#[test]
fn a_lost_point_says_which_agent_has_found_it() {
    for (id, who) in [
        ("f1", "the reviewer (opencode)"),
        ("trial/1", "the agent that tried the app"),
    ] {
        let mut asked = point(id, "It forgets yen");
        asked.finding = None;
        let text = all_of(dispute_page(dispute(vec![asked])));
        let is_review_shown = text.contains("looked at this");
        assert_eq!(is_review_shown, id == "f1", "{text}");
        let text = text.replace(['│', '\n'], " ");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            text.contains(&format!("What {who} has found can't be read any more")),
            "{text}"
        );
    }
}

/// Otherwise the user could side with an agent that has tried something else.
#[test]
fn a_question_about_the_app_says_what_limits_the_trial() {
    let ask = |change: fn(&mut PointTrial)| {
        let mut asked = point_of_the_app();
        change(asked.trial.as_mut().expect("a trial"));
        let text = all_of(dispute_page(dispute(vec![asked])));
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let picture = "There is a picture of it. You can open it on the Agent tab.";
    let no_browser = "The agent had no browser, so it has seen no page.";
    let changed = "may have tried something else: src/tax.rs and 2 more";
    let unknown = "It isn't known any more how the app was tried.";
    let all = [picture, no_browser, changed, unknown];
    let asked = [
        ask(|trial| trial.has_picture = true),
        ask(|trial| trial.about.as_mut().expect("a look").has_browser = false),
        ask(|trial| {
            let about = trial.about.as_mut().expect("a look");
            (about.changed, about.more_changed) = (Some(vec!["src/tax.rs".into()]), 2);
        }),
        ask(|trial| trial.about = None),
    ];
    for (number, text) in asked.iter().enumerate() {
        for (other, limit) in all.iter().enumerate() {
            assert_eq!(text.contains(limit), number == other, "{limit}\n{text}");
        }
    }
}

/// No agent has seen an app that doesn't start.
#[test]
fn a_question_about_an_app_that_did_not_start_names_no_agent_that_tried_it() {
    let mut asked = point_of_the_app();
    let trial = asked.trial.as_mut().expect("a trial");
    trial.about.as_mut().expect("a look").has_started = false;
    let text = all_of(dispute_page(dispute(vec![asked])));
    assert!(text.contains("cruisectl has found this"), "{text}");
    assert!(text.contains("so no agent has tried anything"), "{text}");
    assert!(!text.contains("The agent that tried the app"), "{text}");
}

#[test]
fn a_second_click_never_undoes_a_weakened_check() {
    let page = || weakened_page(vec![check("w1", "it_pays")]);
    no_second_click_is_a_yes(page, &["x Undo"]);
}

/// The page is left and opened again while the first answer is on its way.
#[test]
fn a_refusal_is_for_the_answer_with_its_number() {
    let points = vec![point("f1", "It forgets yen"), point("f2", "It pays twice")];
    let asked = dispute(points);
    let mut ui = dispute_page(asked.clone());
    ui.keys("x");
    let (first, _) = asked_once(&ui.keys("y"));
    ui.key(KeyCode::Esc);
    ui.keys("a");
    tell_page(&mut ui, Ok(page(9, Unsettled::Disputed(asked))));
    ui.keys("x");
    let (second, _) = asked_once(&ui.keys("y"));
    assert_ne!(first, second);

    ui.app.on_message(failed(first, "The disk is full."));
    let done = outcome(second, ActionOutcome::Done(String::new()));
    ui.app.on_message(done);
    assert!(ui.shows("It pays twice"), "{}", ui.text());
    assert!(!ui.shows("It forgets yen"), "{}", ui.text());
}

/// The first one is taken while the same question, asked again, still waits for its own.
#[test]
fn an_answer_that_was_taken_says_nothing_about_a_later_one() {
    let points = vec![point("f1", "It forgets yen"), point("f2", "It pays twice")];
    let asked = dispute(points);
    let mut ui = dispute_page(asked.clone());
    ui.keys("x");
    let (first, _) = asked_once(&ui.keys("y"));
    ui.key(KeyCode::Esc);
    ui.keys("a");
    tell_page(&mut ui, Ok(page(9, Unsettled::Disputed(asked))));
    ui.keys("x");
    asked_once(&ui.keys("y"));

    ui.app
        .on_message(outcome(first, ActionOutcome::Done(String::new())));
    assert!(ui.shows("It forgets yen"), "{}", ui.text());
}

/// A key without the engine sends nothing, so nobody has to answer it.
#[test]
fn what_was_not_sent_without_the_engine_can_be_sent_later() {
    let mut ui = weakened_page(vec![check("w1", "it_pays")]);
    ui.keys("aIt was old");
    ui.app.on_disconnect();
    assert_eq!(asked_for(&ui.ctrl('s')), []);
    ui.app.on_message(same_version());
    assert!(ui.shows("It was old"), "{}", ui.text());
    asked_once(&ui.ctrl('s'));
}
