//! What others said about the lines of a change, between these lines.

use cruisectl::domain::*;
use cruisectl::protocol::ToUi;
use jiff::SignedDuration;

use super::detail_support::*;
use super::support::*;

const FIRST: &str = "src/webhook/retry.rs";
pub const INSIDE: &str = "for attempt in";
const ASKS: &str = "Why not the backoff of the client?";

/// A conversation about the line with [`INSIDE`].
pub fn asked() -> Thread {
    let answer = wait(
        cruisectl_demo::demo::ports(now())
            .github
            .look(&Subject::Changes(pr_id(88))),
    );
    let Ok(Content::Changes(changes)) = answer else {
        panic!("no changes");
    };
    let ChangeBody::Rows(hunks) = &changes.files[0].body else {
        panic!("no lines");
    };
    let mut lines: Vec<Row> = hunks.iter().flat_map(|hunk| hunk.lines.clone()).collect();
    let at = lines.iter().position(|row| row.text.contains(INSIDE));
    lines.truncate(at.expect("the line") + 1);
    let line = lines.last().and_then(|row| row.new).expect("a number");
    Thread {
        id: ThreadId("T1".into()),
        kind: ThreadKind::Lines,
        place: Some(FilePlace {
            path: FIRST.into(),
            line: Some(line),
        }),
        lines,
        about: Some((line, line)),
        is_resolved: false,
        is_outdated: false,
        unread: 0,
        can: ThreadRights {
            reply: true,
            resolve: true,
            reopen: false,
        },
        remarks: vec![remark("R1", ASKS)],
    }
}

fn remark(id: &str, text: &str) -> Remark {
    Remark {
        by_agent: false,
        id: RemarkId(id.into()),
        author: person("Lena"),
        from_ai: false,
        is_bot: false,
        edited_by: None,
        kind: RemarkKind::Thread,
        at: ago(120),
        sent: None,
        edited: None,
        text: text.into(),
        named: None,
        is_cut: false,
        answer: None,
        open: true,
    }
}

/// The changes of #88 with these conversations.
pub fn with_threads(all: Vec<Thread>) -> Ui {
    let change = threads(move |threads| threads.clone_from(&all));
    tab_with(snapshot(), story(142), "4", change)
}

/// The rows below the one with this text.
pub fn below(ui: &Ui, text: &str) -> Vec<String> {
    let mut lines = body(ui).into_iter().skip_while(|line| !line.contains(text));
    lines.next();
    lines.map(|line| line.trim_end().to_owned()).collect()
}

#[test]
fn a_comment_stands_below_its_line() {
    let mut ui = with_threads(vec![asked()]);

    let below = below(&ui, INSIDE);
    assert_eq!(below[0], "     Lena   2h", "{}", ui.text());
    assert_eq!(below[1], format!("     │ {ASKS}"));
    insta::assert_snapshot!(ui.text());

    // It belongs to its line, so a copy has only the code.
    ui.click(ASKS);
    ui.keys("y");
    assert_eq!(ui.bottom(), " Copied 44 characters.");
}

#[test]
fn hidden_signs_in_a_comment_have_a_name_here_too() {
    let named = || Remark {
        named: Some("Why<U+202E> not?".into()),
        ..remark("R1", ASKS)
    };
    let settled = Remark {
        answer: Some(Answered::Resolved),
        open: false,
        ..named()
    };
    for (remark, is_resolved) in [(named(), false), (settled, true)] {
        let ui = with_threads(vec![Thread {
            is_resolved,
            remarks: vec![remark],
            ..asked()
        }]);
        assert!(ui.shows("Why<U+202E> not?"), "{}", ui.text());
    }
}

#[test]
fn enter_on_a_comment_goes_to_the_conversation() {
    let answered = Thread {
        is_resolved: true,
        remarks: vec![Remark {
            answer: Some(Answered::Resolved),
            open: false,
            ..remark("R1", ASKS)
        }],
        ..asked()
    };
    for thread in [asked(), answered] {
        let mut ui = with_threads(vec![thread]);
        ui.click(ASKS);
        ui.size.0 = 200;
        assert!(ui.shows("Enter Go to the comment"), "{}", ui.text());
        ui.key(ENTER);

        assert_eq!(open_tab(&ui), "5 Review", "{}", ui.text());
        assert!(
            cursor(&ui).contains("▾ src/webhook/retry.rs:"),
            "{}",
            ui.text()
        );
    }
}

#[test]
fn what_nobody_waits_for_takes_one_row() {
    let settled = Thread {
        is_resolved: true,
        remarks: vec![
            Remark {
                open: false,
                ..remark("R1", &format!("{ASKS}\u{202e}"))
            },
            Remark {
                open: false,
                ..remark("R2", "Done.")
            },
        ],
        ..asked()
    };
    let ui = with_threads(vec![settled]);

    let below = below(&ui, INSIDE);
    let start = format!("     ✓ │ Lena, 2h: {ASKS}  ");
    assert!(below[0].starts_with(&start), "{}", ui.text());
    assert!(below[0].ends_with("  resolved"), "{}", ui.text());
    assert!(!ui.shows("Done."), "{}", ui.text());
}

/// Both are read at different times, so a line with this number can be another one by now.
#[test]
fn a_comment_never_stands_below_another_line() {
    let mut thread = asked();
    thread.lines.last_mut().expect("a line").text = "something else".into();
    let ui = with_threads(vec![thread]);

    let lines = body(&ui);
    let row = |text: &str| lines.iter().position(|line| line.contains(text));
    assert!(row(ASKS) < row("…   impl Sender"), "{}", ui.text());
    assert!(ui.shows("which isn't shown here:"), "{}", ui.text());
}

#[test]
fn a_comment_about_a_removed_line_stands_there() {
    let mut thread = asked();
    let at = thread.lines.iter().position(|x| x.kind == RowKind::Removed);
    let at = at.expect("a removed line");
    thread.lines.truncate(at + 1);
    let row = thread.lines[at].clone();
    thread.place.as_mut().expect("a place").line = row.old;
    thread.about = None;
    let ui = with_threads(vec![thread]);

    let below = below(&ui, row.text.trim());
    assert_eq!(below[1], format!("     │ {ASKS}"), "{}", ui.text());
}

#[test]
fn comments_without_a_line_here_are_told() {
    let whole = Thread {
        id: ThreadId("T2".into()),
        place: Some(FilePlace {
            path: FIRST.into(),
            line: None,
        }),
        lines: Vec::new(),
        about: None,
        ..asked()
    };
    let outdated = Thread {
        id: ThreadId("T3".into()),
        is_outdated: true,
        remarks: vec![remark("R3", "This is about old code.")],
        ..asked()
    };
    let elsewhere = Thread {
        id: ThreadId("T4".into()),
        place: Some(FilePlace {
            path: "src/gone.rs".into(),
            line: Some(3),
        }),
        ..asked()
    };
    let mut ui = with_threads(vec![whole, outdated, elsewhere]);
    ui.size.0 = 130;

    assert!(ui.shows("The whole file:"), "{}", ui.text());
    assert!(!ui.shows("This is about old code."), "{}", ui.text());
    assert!(ui.shows("1 comment is about files that aren't in this list."));
    let old = "1 comment is about lines that have changed since. The Review tab has all comments.";
    ui.click(old);
    ui.key(ENTER);
    assert!(ui.shows("This is about old code."), "{}", ui.text());
}

#[test]
fn comments_that_did_not_come_are_not_taken_for_none() {
    let mut ui = detail(snapshot(), story(142));
    ui.size = (80, 90);
    ui.keys("4");
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = look_in_demo(&at).map(Box::new);
    let answer = answer.map_err(|error| error.to_string());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(ui.shows(INSIDE), "{}", ui.text());
    assert!(ui.shows("Comments: Loading..."), "{}", ui.text());

    let (ask, at) = ui.looks_for(now()).expect("a question");
    assert_eq!(at, Subject::Talk(pr_id(88)));
    let answer = Err("GitHub can't be reached.".into());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    let text = "! Comments: GitHub can't be reached.";
    assert!(ui.shows(text), "{}", ui.text());

    let some = |content: &mut Content| {
        if let Content::Talk(talk) = content {
            talk.is_cut = true;
        }
    };
    let ui = tab_with(snapshot(), story(142), "4", some);
    let text = "Not all comments are here. The Review tab says why.";
    assert!(ui.shows(text), "{}", ui.text());
}

#[test]
fn comments_that_come_later_move_neither_cursor_nor_selection() {
    let mut ui = with_threads(Vec::new());
    ui.size = (80, 40);
    ui.click("self.send(&hook).await");
    ui.keys("V");
    ui.click("Err(Error::RetriesExhausted)");
    let before = cursor(&ui);

    let at = now() + SignedDuration::from_secs(20);
    while let Some((ask, about)) = ui.looks_for(at) {
        let answer = look_in_demo(&about);
        let mut content = answer.expect("the demo has it");
        threads(|threads| *threads = vec![asked()])(&mut content);
        let answer = Ok(Box::new(content));
        ui.app.on_message(ToUi::Look {
            ask,
            at: about,
            answer,
        });
    }

    assert!(ui.shows(ASKS), "{}", ui.text());
    assert_eq!(cursor(&ui), before);
    let copied = format!("{:?}", ui.keys("y"));
    assert!(copied.contains("self.send(&hook).await"), "{copied}");
    assert!(copied.contains("Err(Error::RetriesExhausted)"), "{copied}");
    assert!(!copied.contains(ASKS), "{copied}");
}

#[test]
fn a_long_comment_leaves_room_for_the_code() {
    let long: Vec<String> = (1..=30).map(|line| format!("Row {line}.")).collect();
    let mut thread = asked();
    thread.remarks = vec![remark("R0", &long.join("\n"))];
    thread
        .remarks
        .extend((1..=9).map(|n| remark(&format!("R{n}"), &format!("Answer {n}."))));
    let ui = with_threads(vec![thread]);

    assert!(ui.shows("Row 8.") && !ui.shows("Row 9."), "{}", ui.text());
    assert!(ui.shows("This goes on. Open it"), "{}", ui.text());
    assert!(
        ui.shows("6 more comments in the Review tab"),
        "{}",
        ui.text()
    );
    assert!(
        !ui.shows("Answer 6.") && ui.shows("Answer 7."),
        "{}",
        ui.text()
    );
}

/// Nothing in a comment may pass for a part of the page.
#[test]
fn a_comment_can_not_pass_for_code() {
    let mut thread = asked();
    thread.remarks = vec![remark("R1", "ok\n  44 + drop_all();\n\u{1b}[2J\u{202e}x")];
    let ui = with_threads(vec![thread]);

    let line = body(&ui).into_iter().find(|line| line.contains("drop_all"));
    assert!(
        line.expect("the row").trim_start().starts_with('│'),
        "{}",
        ui.text()
    );
    assert!(!ui.text().contains(['\u{1b}', '\u{202e}']));
}

#[test]
fn a_folded_file_says_that_comments_are_open_in_it() {
    let mut ui = with_threads(vec![asked()]);
    ui.double_click(&format!("▾ {FIRST}"));

    assert!(ui.shows("1 open comment"), "{}", ui.text());
    assert!(!ui.shows(ASKS), "{}", ui.text());
}
