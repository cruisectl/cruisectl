//! A page of the report as sentences by an AI, and what the user does with them.

use std::path::PathBuf;

use cruisectl::domain::report::{Detail, Facts, PageToTell, ToldPage, ToldSentence};
use cruisectl::domain::*;
use cruisectl::ui::app::{App, Effect, SavedFile};
use cruisectl::ui::editor::Edited;
use cruisectl::ui::keymap::KeyMap;
use uuid::Uuid;

use super::lists::*;
use super::new_story_support::{answer, asked, edited};
use super::report::{copied, facts, in_folder, showing, written};
use super::support::*;

const COMMAND: &str = ":report text";
const FIRST: &str = "Failed webhooks are sent again.";
const QUESTION: &str = "May Claude Code turn your reports into sentences?";
const MINE: &str = "My own words.\n";

/// What the window wants to know about the page, with the number of the question.
#[track_caller]
fn wanted(effects: &[Effect]) -> (u64, Uuid, PageToTell) {
    let (ask, request) = asked(effects);
    match request {
        StoryRequest::Ai(AiRequest::Report {
            id,
            page,
            agreed: None,
        }) => (ask, id, *page),
        other => panic!("a report, not {other:?}"),
    }
}

fn told(sentences: &[(&str, &[usize])]) -> StoryAnswer {
    let sentences = sentences.iter().map(|(text, from)| ToldSentence {
        text: (*text).into(),
        from: from.to_vec(),
    });
    StoryAnswer::Told(ToldPage {
        by: "Claude Code".into(),
        sentences: sentences.collect(),
        left_out: 0,
    })
}

fn first() -> StoryAnswer {
    told(&[(FIRST, &[1, 2])])
}

#[track_caller]
fn ask(ui: &mut Ui) -> u64 {
    wanted(&ui.command(COMMAND)).0
}

/// Today, with the text of an AI on the screen.
fn with_text() -> Ui {
    let mut ui = in_folder(showing(facts()));
    ui.size = (110, 30);
    let ask = ask(&mut ui);
    answer(&mut ui, ask, first());
    assert_shows(&ui, &[FIRST_SHOWN]);
    ui
}

/// The dot is behind the names of the entries.
const FIRST_SHOWN: &str = "Failed webhooks are sent again (PAY-142, ";

/// The user has changed it in the editor.
fn changed() -> Ui {
    let mut ui = with_text();
    ui.keys("e");
    ui.app.on_edited_text(edited(MINE));
    assert_shows(&ui, &["My own words."]);
    ui
}

#[test]
fn a_long_text_has_the_same_moves_as_every_page() {
    let mut ui = with_text();
    ui.keys("e");
    let part: String = (1..=20).map(|line| format!("- Line {line}\n")).collect();
    let long = format!("Morning:\n\n{part}\nEvening:\n\n{part}");
    ui.app.on_edited_text(edited(&long));
    let top = ui.text();
    for (there, back) in [("fd", "bu"), ("ey", ""), ("ee", "yy")] {
        for key in there.chars().chain(back.chars()) {
            let before = ui.text();
            ui.ctrl(key);
            assert_ne!(ui.text(), before, "{key}");
        }
    }
    ui.keys("gg");
    assert_eq!(ui.text(), top);
    ui.keys("}");
    assert_ne!(ui.text(), top);
    ui.keys("{");
    assert_eq!(ui.text(), top);
}

fn needs_yes() -> (AiTarget, StoryAnswer) {
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };
    let question = StoryAnswer::NeedsAiConsent {
        question: QUESTION.into(),
        target: Box::new(target.clone()),
        unsaved: Vec::new(),
    };
    (target, question)
}

fn as_somebody_else() -> Snapshot {
    let mut other = real_snapshot();
    other.github_me.as_mut().expect("a login").id = "U_somebody".into();
    other
}

#[test]
fn the_ai_gets_the_page_on_the_screen() {
    let mut ui = showing(facts());

    let (_, _, page) = wanted(&ui.command(COMMAND));

    assert_eq!(page.detail, Detail::All);
    assert_eq!(page.entries().count(), 4);
    assert_shows(&ui, &["AI writes a report", "The AI writes the text"]);
    // The list stays for as long as that takes.
    assert_shows(&ui, &["Merged"]);
}

#[test]
fn for_a_client_the_ai_gets_what_a_client_may_see() {
    let mut ui = showing(facts());
    ui.command(":report client");
    let (_, _, page) = wanted(&ui.command(COMMAND));
    assert_eq!(page.detail, Detail::ForClient);
}

#[test]
fn nothing_goes_to_an_ai_before_a_yes() {
    let mut ui = showing(facts());
    let (number, id, page) = wanted(&ui.command(COMMAND));
    let (target, question) = needs_yes();
    answer(&mut ui, number, question.clone());
    assert_shows(&ui, &[QUESTION]);

    let (_, request) = asked(&ui.keys("y"));

    let expected = AiRequest::Report {
        id,
        page: Box::new(page),
        agreed: Some(target),
    };
    assert_eq!(request, StoryRequest::Ai(expected));

    let mut ui = showing(facts());
    let number = ask(&mut ui);
    answer(&mut ui, number, question);
    assert_eq!(ui.keys("n"), []);
    assert_shows(&ui, &["Nothing was sent.", "Merged"]);
}

#[test]
fn the_same_command_stops_it() {
    let mut ui = showing(facts());
    let (number, id, _) = wanted(&ui.command(COMMAND));

    let (_, request) = asked(&ui.command(COMMAND));

    assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id }));
    let stopped = StoryAnswer::Failed("You stopped the AI.".into());
    answer(&mut ui, number, stopped);
    assert_shows(&ui, &["You stopped the AI.", "Merged"]);
    // And then it starts one again.
    ask(&mut ui);
}

#[test]
fn the_text_stands_in_the_place_of_the_list() {
    let mut ui = with_text();

    assert_shows(
        &ui,
        &[
            "Today",
            "Claude Code wrote this. Read it before you give it to somebody.",
            "2 entries of the list aren't in it.",
            "2026-03-10",
            "Edit the text",
            "Back to the list",
        ],
    );
    // An address has no place on the screen.
    assert!(!ui.shows("https://"), "{}", ui.text());
    assert!(!ui.shows("Merged"), "{}", ui.text());
    insta::assert_snapshot!("report_text_110x30", ui.text());

    ui.key(ESC);
    assert_shows(&ui, &["Merged"]);
    // It is still there, so nobody pays twice.
    assert_eq!(ui.command(COMMAND), []);
    assert_shows(&ui, &[FIRST_SHOWN]);
    assert_eq!(ui.command(COMMAND), []);
    assert_shows(&ui, &["let an AI write it anew"]);
}

#[test]
fn a_text_that_is_whole_in_view_cannot_scroll() {
    let mut ui = with_text();
    ui.size = (110, 40);
    ui.text();
    ui.ctrl('e');
    assert_eq!(ui.bottom(), " Everything is in view.", "{}", ui.text());
}

#[test]
fn sentences_that_were_left_out_are_counted() {
    for (count, says) in [
        (1, "1 sentence was left out"),
        (3, "3 sentences were left out"),
    ] {
        let mut ui = showing(facts());
        let ask = ask(&mut ui);
        let StoryAnswer::Told(mut page) = first() else {
            panic!("a page");
        };
        page.left_out = count;
        answer(&mut ui, ask, StoryAnswer::Told(page));
        assert_shows(&ui, &[says]);
    }
}

#[test]
fn a_text_that_tells_everything_has_no_note_about_entries() {
    let mut ui = showing(facts());
    let ask = ask(&mut ui);
    answer(&mut ui, ask, told(&[(FIRST, &[1, 2, 3, 4])]));
    assert_shows(&ui, &["Failed webhooks"]);
    assert!(!ui.shows("of the list"), "{}", ui.text());
}

#[test]
fn a_list_that_was_read_anew_says_that_the_text_is_older() {
    let mut ui = with_text();
    let changed = "The list has changed since then.";
    assert!(!ui.shows(changed));
    ui.key(ESC);
    ui.keys("R");
    let mut now = facts();
    now.items.pop();
    super::report::answer(&mut ui, Ok(super::report::report(now)));
    ui.command(COMMAND);
    assert_shows(&ui, &[changed, FIRST_SHOWN]);
}

/// Each page has its own text.
#[test]
fn a_text_that_comes_late_stays_with_its_page() {
    let mut ui = showing(facts());
    let ask = ask(&mut ui);
    ui.keys("h");
    answer(&mut ui, ask, first());
    assert_shows(&ui, &["Yesterday", "The text for 2026-03-10 is ready."]);
    assert!(!ui.shows("Failed webhooks are"), "{}", ui.text());
    ui.keys("l");
    assert_shows(&ui, &["Merged"]);
    ui.command(COMMAND);
    assert_shows(&ui, &["Failed webhooks are"]);
    // Another day shows its list.
    ui.keys("h");
    assert_shows(&ui, &["Nothing was found."]);
    // What a client gets is another page too.
    ui.keys("l");
    ui.command(":report client");
    let (_, _, page) = wanted(&ui.command(COMMAND));
    assert_eq!(page.detail, Detail::ForClient);
}

#[test]
fn the_text_of_another_page_changes_nothing_here() {
    let mut ui = with_text();
    ui.command(":report client");
    let ask = ask(&mut ui);
    ui.command(":report full");
    ui.command(COMMAND);
    // An AI only writes the other one.
    assert!(matches!(ui.keys("e")[..], [Effect::EditText(_)]));
    ui.app.on_edited_text(edited(MINE));
    ui.key(ESC);
    assert_shows(&ui, &["Merged"]);

    answer(&mut ui, ask, told(&[("Something else.", &[1])]));

    assert_shows(&ui, &["The text for 2026-03-10 is ready.", "Merged"]);
    assert!(!ui.shows("My own words."), "{}", ui.text());
}

#[test]
fn a_text_that_comes_while_the_user_is_elsewhere_is_told() {
    let mut ui = showing(facts());
    let ask = ask(&mut ui);
    ui.command(":board");
    answer(&mut ui, ask, first());
    assert_shows(&ui, &["The text for 2026-03-10 is ready."]);
    ui.click("The text for 2026-03-10");
    assert_shows(&ui, &["Merged"]);
}

#[test]
fn it_is_copied_and_saved_as_it_is_written() {
    let mut ui = with_text();
    let text = copied(&mut ui);
    assert!(text.contains("](https://shop.atlassian.net/browse/PAY-142)"));
    assert_shows(&ui, &["Copied the text for 2026-03-10 as Markdown."]);

    ui.command(":report save");
    assert_shows(&ui, &["report-2026-03-10-text.md (text)"]);
    assert!(!ui.shows("(table)"), "{}", ui.text());
    let file = written(&ui.click("report-2026-03-10-text.md (text)"));
    assert_eq!(file.text, text);
    assert_eq!(
        file.path.file_name(),
        PathBuf::from("report-2026-03-10-text.md").file_name()
    );

    assert_eq!(ui.command(":report save week.csv"), []);
    assert_shows(&ui, &["A text can only be saved as .md."]);
    // The list still can.
    ui.key(ESC);
    let list = written(&ui.command(":report save week.csv"));
    assert!(list.text.contains("Retry failed webhooks"));
}

#[test]
fn the_text_can_be_changed_in_the_users_editor() {
    let mut ui = with_text();
    let [Effect::EditText(text)] = &ui.keys("e")[..] else {
        panic!("an editor");
    };
    assert!(text.contains("Failed webhooks are sent again"), "{text}");

    ui.app.on_edited_text(edited(MINE));

    assert_shows(&ui, &["My own words."]);
    assert_eq!(copied(&mut ui), MINE);
}

#[test]
fn an_editor_that_failed_or_an_empty_text_changes_nothing() {
    let mut ui = with_text();
    ui.keys("e");
    ui.app
        .on_edited_text(Edited::failed("No editor was found.".into()));
    assert_shows(&ui, &["No editor was found.", FIRST_SHOWN]);
    ui.keys("e");
    ui.app.on_edited_text(edited(" \n"));
    assert_shows(&ui, &["An empty text isn't kept", FIRST_SHOWN]);
    // Nothing would be lost.
    assert_eq!(ui.command(":q"), [Effect::Quit]);
}

#[test]
fn own_changes_are_never_replaced_without_a_question() {
    let mut ui = changed();

    assert_eq!(ui.keys("R"), []);
    assert_shows(&ui, &["Let an AI write it anew, without your changes?"]);
    assert_eq!(ui.keys("n"), []);
    assert_shows(&ui, &["Your text stays as it is.", "My own words."]);

    ui.keys("R");
    let (ask, ..) = wanted(&ui.keys("y"));
    // It stays until there is another one, and nobody changes it for nothing.
    assert_shows(&ui, &["My own words."]);
    for key in ["e", "R"] {
        assert_eq!(ui.keys(key), []);
        assert_shows(&ui, &["An AI is still writing."]);
        assert!(!ui.shows("without your changes?"), "{}", ui.text());
        ui.keys("j");
    }
    answer(&mut ui, ask, first());
    assert_shows(&ui, &[FIRST_SHOWN]);
}

#[test]
fn a_text_without_changes_is_written_anew_at_once() {
    let mut ui = with_text();
    // The editor was closed without a change.
    let [Effect::EditText(text)] = &ui.keys("e")[..] else {
        panic!("an editor");
    };
    ui.app.on_edited_text(edited(text));
    let (ask, ..) = wanted(&ui.keys("R"));
    // Only one at a time.
    assert_eq!(ui.keys("R"), []);
    assert_shows(&ui, &["An AI is still writing."]);
    answer(&mut ui, ask, told(&[("Something else.", &[3])]));
    assert_shows(&ui, &["Something else (OLD-7)"]);
    assert!(!ui.shows("Failed webhooks are"), "{}", ui.text());
}

#[test]
fn changes_that_are_in_no_file_are_asked_about() {
    let mut ui = changed();
    assert_eq!(ui.command(":q"), []);
    assert_shows(
        &ui,
        &["Your text for 2026-03-10 is in no file yet. Quit anyway?"],
    );
    ui.keys("n");

    let file = written(&ui.command(":report save mine.md"));
    let saved = file.clone();
    ui.app.on_saved(file, Ok(SavedFile::Done));
    assert_shows(&ui, &["Saved", "mine.md"]);
    assert_eq!(ui.command(":q"), [Effect::Quit]);

    // The file has an older one.
    ui.keys("e");
    ui.app.on_edited_text(edited("Newer words."));
    ui.app.on_saved(saved, Ok(SavedFile::Done));
    assert_eq!(ui.command(":q"), []);
}

#[test]
fn a_text_doesnt_outlive_another_login() {
    let mut ui = changed();
    receive(&mut ui, as_somebody_else());
    assert_shows(&ui, &["your text of the report is gone"]);
    assert_eq!(ui.command(":q"), [Effect::Quit]);

    // Nobody knows yet what comes back from the editor.
    let mut ui = with_text();
    ui.keys("e");
    receive(&mut ui, as_somebody_else());
    assert_shows(&ui, &["your text of the report is gone"]);

    // Nobody misses a text that they haven't changed.
    let mut ui = with_text();
    receive(&mut ui, as_somebody_else());
    assert!(!ui.shows("is gone"), "{}", ui.text());
    assert!(!ui.shows("Failed webhooks are"), "{}", ui.text());
}

#[test]
fn a_question_about_the_page_of_somebody_else_closes() {
    let mut ui = showing(facts());
    let number = ask(&mut ui);
    answer(&mut ui, number, needs_yes().1);
    receive(&mut ui, as_somebody_else());
    assert!(!ui.shows(QUESTION), "{}", ui.text());

    let mut ui = showing(facts());
    let number = ask(&mut ui);
    receive(&mut ui, as_somebody_else());
    answer(&mut ui, number, first());
    assert_shows(&ui, &["the text of the report is gone"]);
    assert!(!ui.shows("Failed webhooks are"), "{}", ui.text());
}

#[test]
fn the_cursor_goes_through_the_text_and_opens_its_links() {
    let mut ui = with_text();
    // The heading has no link.
    assert_eq!(ui.keys("o"), []);
    assert_shows(&ui, &["This row has no page."]);
    // Its only sentence names three.
    ui.keys("G");
    assert_eq!(ui.keys("o"), []);
    assert_shows(&ui, &["Which page?", "PAY-142", "4f2a9c1"]);
    let page = "https://github.com/shop/billing-api/commit/4f2a9c1d77";
    assert_eq!(ui.keys("2"), [Effect::Browse(page.into())]);

    let link = "[mine](https://shop.atlassian.net/browse/PAY-142)";
    ui.keys("e");
    ui.app
        .on_edited_text(edited(&format!("First.\n\nThis {link}, and again {link}.")));
    ui.keys("gg");
    assert_eq!(ui.keys("o"), []);
    ui.click("This mine");
    let page = "https://shop.atlassian.net/browse/PAY-142";
    let app = std::mem::replace(&mut ui.app, App::new(KeyMap::default()));
    ui.app = app.with_site(Some("shop.atlassian.net".into()));
    assert_eq!(ui.keys("o"), [Effect::Browse(page.into())]);
}

#[test]
fn a_long_text_scrolls_with_the_wheel() {
    let mut ui = with_text();
    ui.keys("e");
    let long: String = (1..=60)
        .map(|number| format!("Line {number}.\n\n"))
        .collect();
    ui.app.on_edited_text(edited(&long));
    assert!(!ui.shows("Line 60."), "{}", ui.text());
    let place = ui.place_of("Line 5.");
    for _ in 0..50 {
        ui.mouse(crossterm::event::MouseEventKind::ScrollDown, place);
    }
    assert_shows(&ui, &["Line 60."]);
}

#[test]
fn what_the_user_writes_is_shown_as_it_is() {
    for (typed, shown) in [
        ("A [b", "A [b"),
        ("A [b] c", "A [b] c"),
        ("A [b](c d) e", "A [b](c d) e"),
        ("A \\_b\\_ c", "A _b_ c"),
        ("#hash and 1. dot", "#hash and 1. dot"),
        ("ü \\", "ü \\"),
        ("[x\\]y](https://github.com/shop) z", "x]y"),
        // The text says another address than the one behind it.
        ("[github.com](https://evil.example)", "evil.example"),
    ] {
        let mut ui = with_text();
        ui.keys("e");
        ui.app.on_edited_text(edited(typed));
        assert_shows(&ui, &[shown]);
    }
}

#[test]
fn a_filter_is_for_the_list() {
    let mut ui = with_text();
    ui.keys("/");
    ui.keys("Merged");
    ui.key(ENTER);
    assert_shows(&ui, &["Merged"]);
    assert!(!ui.shows("Failed webhooks are"), "{}", ui.text());
}

#[test]
fn without_a_report_there_is_nothing_to_tell() {
    let mut ui = Ui::real();
    assert_eq!(ui.command(COMMAND), []);
    assert_shows(&ui, &["Open the report first, with :report."]);
    let mut ui = open(":report", real_snapshot());
    assert_eq!(ui.command(COMMAND), []);
    assert_shows(&ui, &["The report isn't here yet."]);
}

/// The list is the usual way, and it needs no AI.
#[test]
fn without_an_agent_the_list_is_there() {
    let mut ui = in_folder(showing(facts()));
    let number = ask(&mut ui);
    let why = "Your settings turn off all AI programs, so nothing was sent.";
    answer(&mut ui, number, StoryAnswer::Failed(why.into()));
    assert_shows(&ui, &[why, "Merged"]);
    assert!(copied(&mut ui).contains("Retry failed webhooks"));
}

#[test]
fn an_engine_that_stopped_says_how_to_go_on() {
    let mut ui = showing(facts());
    ask(&mut ui);
    ui.app.on_disconnect();
    assert_shows(&ui, &["while an AI wrote the text of a report"]);
    assert!(!ui.shows("AI writes a report"), "{}", ui.text());
    assert_eq!(ui.command(COMMAND), []);
}

#[test]
fn a_page_with_nothing_on_it_is_left_to_the_engine() {
    let mut ui = showing(Facts::default());
    let (_, _, page) = wanted(&ui.command(COMMAND));
    assert_eq!(page.entries().count(), 0);
}
