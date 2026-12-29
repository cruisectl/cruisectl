//! Vim's keys in the text of a comment, and what they mean to somebody who doesn't know them.

use crossterm::event::KeyCode;
use cruisectl::domain::*;
use cruisectl::terminal::CursorShape;

use super::posts_support::*;
use super::support::*;

pub const REDO: char = '\u{12}';
const CTRL_D: char = '\u{4}';
const CTRL_U: char = '\u{15}';
const KEPT: &str = "The draft is kept. :wq or Ctrl+s sends it.";
pub const LEAVE: char = '\u{1b}';

pub fn with_text(text: &str) -> Ui {
    let mut page = page(PostKind::Comment);
    page.input.text = text.into();
    form_with(page)
}

/// Control characters stand for the key with Ctrl, except for Enter.
pub fn press(ui: &mut Ui, keys: &str) {
    for key in keys.chars() {
        match key {
            LEAVE => ui.key(ESC),
            '\n' => ui.key(ENTER),
            '\u{1}'..='\u{1a}' => ui.ctrl(char::from(key as u8 + b'a' - 1)),
            key => ui.key(KeyCode::Char(key)),
        };
    }
}

pub fn text_of(ui: &mut Ui) -> String {
    typed(&ui.ctrl('s')).input.text
}

/// What the text is after these keys, pressed on its first letter.
pub fn text_after(text: &str, keys: &str) -> String {
    let mut ui = with_text(text);
    press(&mut ui, "\u{1b}gg0");
    press(&mut ui, keys);
    text_of(&mut ui)
}

/// The same with a `|` before the letter that the cursor is on.
pub fn place_after(text: &str, keys: &str) -> String {
    text_after(text, &format!("{keys}i|"))
}

#[track_caller]
pub fn assert_places(text: &str, places: &[(&str, &str)]) {
    for (keys, expected) in places {
        assert_eq!(place_after(text, keys), *expected, "{keys:?}");
    }
}

pub fn is_open(ui: &Ui) -> bool {
    ui.shows("Who sees it")
}

#[test]
fn the_first_esc_ends_typing_and_the_second_closes() {
    let mut ui = form();
    ui.keys("It works");
    assert!(ui.shows("TYPING   Ctrl+s Send   Esc Stop typing"));
    ui.key(ESC);
    assert!(is_open(&ui), "{}", ui.text());
    assert!(ui.shows("NAVIGATION   i Type   Ctrl+s Send   Esc Close"));
    let (ask, _) = asked(&ui.key(ESC));
    kept(&mut ui, ask);
    assert!(!is_open(&ui), "{}", ui.text());
    assert!(ui.bottom().contains("Kept as a draft"), "{}", ui.bottom());
}

/// There is no typing to end, and nothing to move in.
#[test]
fn an_empty_text_closes_at_once() {
    let mut ui = form();
    ui.key(ESC);
    assert!(!is_open(&ui), "{}", ui.text());
}

/// There is something to lose: the comment in Jira.
#[test]
fn an_edited_comment_without_text_ends_typing_first() {
    let mut page = page(PostKind::Edit("32".into()));
    page.input.text = "Hm".into();
    let mut ui = form_with(page);
    ui.key(BACKSPACE);
    ui.key(BACKSPACE);
    ui.key(ESC);
    assert!(is_open(&ui) && ui.shows("NAVIGATION"), "{}", ui.text());
    ui.keys("u");
    assert_eq!(text_of(&mut ui), "Hm");
}

#[test]
fn the_cursor_shows_whether_letters_are_text() {
    let mut ui = with_text("One");
    assert_eq!(ui.app.cursor_shape(), Some((CursorShape::Bar, false)));
    ui.key(ESC);
    assert_eq!(ui.app.cursor_shape(), None);
    ui.keys("i");
    assert_eq!(ui.app.cursor_shape(), Some((CursorShape::Bar, false)));
}

/// Who doesn't know these keys and types on is told how to go on.
#[test]
fn a_letter_without_a_meaning_says_how_to_type() {
    let mut ui = with_text("One");
    ui.key(ESC);
    let says = "You aren't typing. Press i to type, or u to take back the last change.";
    for key in ["Q", "+", "gx", "dm"] {
        ui.keys(key);
        assert!(ui.shows(says), "{key}: {}", ui.text());
        ui.keys("h");
        assert!(!ui.shows(says), "{key}: {}", ui.text());
    }
    assert_eq!(text_of(&mut ui), "One");
}

#[test]
fn typing_begins_with_a_key_or_a_click() {
    type Begin<'a> = (&'a str, &'a dyn Fn(&mut Ui));
    let begin: [Begin<'_>; 4] = [
        ("i", &|ui| drop(ui.keys("i"))),
        ("Enter", &|ui| drop(ui.key(ENTER))),
        ("the hint", &|ui| drop(ui.click("i Type"))),
        ("the text", &|ui| drop(ui.click("two"))),
    ];
    for (name, begin) in begin {
        let mut ui = with_text("One two");
        ui.key(ESC);
        ui.keys("b");
        begin(&mut ui);
        assert!(ui.shows("TYPING"), "{name}: {}", ui.text());
        ui.keys("dd ");
        assert_eq!(text_of(&mut ui), "One dd two", "{name}");
    }
}

#[test]
fn letters_lines_and_words() {
    assert_places(
        "Shops lose, in-flight\n\n  orders ok",
        &[
            ("", "|Shops lose, in-flight\n\n  orders ok"),
            ("l", "S|hops lose, in-flight\n\n  orders ok"),
            ("3lh", "Sh|ops lose, in-flight\n\n  orders ok"),
            ("w", "Shops |lose, in-flight\n\n  orders ok"),
            ("2w", "Shops lose|, in-flight\n\n  orders ok"),
            ("2W", "Shops lose, |in-flight\n\n  orders ok"),
            ("e", "Shop|s lose, in-flight\n\n  orders ok"),
            ("ee", "Shops los|e, in-flight\n\n  orders ok"),
            ("2E", "Shops lose|, in-flight\n\n  orders ok"),
            ("$", "Shops lose, in-fligh|t\n\n  orders ok"),
            ("$b", "Shops lose, in-|flight\n\n  orders ok"),
            ("$B", "Shops lose, |in-flight\n\n  orders ok"),
            ("$w", "Shops lose, in-flight\n|\n  orders ok"),
            ("$ww", "Shops lose, in-flight\n\n  |orders ok"),
            ("Gb", "Shops lose, in-flight\n|\n  orders ok"),
            ("G", "Shops lose, in-flight\n\n  |orders ok"),
            ("G0", "Shops lose, in-flight\n\n|  orders ok"),
            ("G0^", "Shops lose, in-flight\n\n  |orders ok"),
            ("3G", "Shops lose, in-flight\n\n  |orders ok"),
            ("99G", "Shops lose, in-flight\n\n  |orders ok"),
            ("2gg", "Shops lose, in-flight\n|\n  orders ok"),
            ("}", "Shops lose, in-flight\n|\n  orders ok"),
            ("G{", "Shops lose, in-flight\n|\n  orders ok"),
            ("99l", "Shops lose, in-fligh|t\n\n  orders ok"),
            ("99w", "Shops lose, in-flight\n\n  orders o|k"),
        ],
    );
}

/// As in Vim, a short line on the way doesn't change the column.
#[test]
fn up_and_down_keep_the_column() {
    let text = "Shops lose\n\nsome orders";
    assert_places(
        text,
        &[
            ("4lj", "Shops lose\n|\nsome orders"),
            ("4ljj", "Shops lose\n\nsome| orders"),
            ("4l2jk", "Shops lose\n|\nsome orders"),
            ("$jj", "Shops lose\n\nsome order|s"),
            ("9j9k", "|Shops lose\n\nsome orders"),
        ],
    );
}

/// Vim jumps over the rest of a long line, but here most lines are whole paragraphs.
#[test]
fn up_and_down_go_through_the_rows_of_a_long_line() {
    let long = "word ".repeat(40);
    let mut ui = with_text(long.trim_end());
    press(&mut ui, "\u{1b}gg0j");
    press(&mut ui, "i|");
    let text = text_of(&mut ui);
    let row = text.find('|').expect("the cursor");
    assert!(row > 0 && row < long.len() / 2, "{row}");
    assert!(text_after(&long, "$i|").ends_with("| "), "a whole line");
}

#[test]
fn arrows_work_as_the_letters_do() {
    let mut ui = with_text("One two\nthree");
    ui.key(ESC);
    for key in [KeyCode::Up, KeyCode::Home, KeyCode::Right, KeyCode::Delete] {
        ui.key(key);
    }
    ui.key(KeyCode::Down);
    ui.key(KeyCode::End);
    ui.key(BACKSPACE);
    ui.keys("i|");
    assert_eq!(text_of(&mut ui), "Oe two\nthr|ee");
}

#[test]
fn half_a_page_and_a_page() {
    let text: Vec<String> = (1..=200).map(|line| line.to_string()).collect();
    let line = |keys: &str| {
        let after = place_after(&text.join("\n"), keys);
        let before = after.split('|').next().unwrap_or_default().to_string();
        before.matches('\n').count()
    };
    let half = line(&CTRL_D.to_string());
    assert!((10..40).contains(&half), "{half}");
    assert_eq!(line(&format!("{CTRL_D}{CTRL_D}{CTRL_U}")), half);
    assert_eq!(line(&format!("{CTRL_D}{CTRL_U}{CTRL_U}")), 0);
}

#[test]
fn typing_begins_where_the_key_says() {
    for (keys, expected) in [
        ("2wi_", "  One _two\nthree"),
        ("2wa_", "  One t_wo\nthree"),
        ("2wI_", "  _One two\nthree"),
        ("A_", "  One two_\nthree"),
        ("o_", "  One two\n_\nthree"),
        ("O_", "_\n  One two\nthree"),
        ("Go_", "  One two\nthree\n_"),
        ("s_", "_ One two\nthree"),
        ("S_", "_\nthree"),
        ("2wC_", "  One _\nthree"),
    ] {
        assert_eq!(text_after("  One two\nthree", keys), expected, "{keys}");
    }
}

#[test]
fn deleting_takes_what_the_move_goes_over() {
    let text = "One two, three\nfour\nfive";
    for (keys, expected) in [
        ("x", "|ne two, three\nfour\nfive"),
        ("3x", "| two, three\nfour\nfive"),
        ("99x", "|\nfour\nfive"),
        ("wX", "One|two, three\nfour\nfive"),
        ("dw", "|two, three\nfour\nfive"),
        ("d2w", "|, three\nfour\nfive"),
        ("2dw", "|, three\nfour\nfive"),
        ("de", "| two, three\nfour\nfive"),
        ("wdb", "|two, three\nfour\nfive"),
        ("wd0", "|two, three\nfour\nfive"),
        ("wD", "One| \nfour\nfive"),
        ("wd$", "One| \nfour\nfive"),
        ("wdiw", "One |, three\nfour\nfive"),
        ("daw", "|two, three\nfour\nfive"),
        // The line behind the last word stays.
        ("$dw", "One two, thr|e\nfour\nfive"),
        ("dd", "|four\nfive"),
        ("2dd", "|five"),
        ("d2d", "|five"),
        ("dj", "|five"),
        ("Gdd", "One two, three\n|four"),
        ("Gdk", "|One two, three"),
        ("jdgg", "|five"),
        ("jdG", "|One two, three"),
        ("dG", "|"),
        // There is no such line.
        ("Gdj", "One two, three\nfour\n|five"),
    ] {
        assert_eq!(place_after(text, keys), expected, "{keys}");
    }
}

#[test]
fn changing_deletes_and_begins_to_type() {
    for (keys, expected) in [
        ("cwTwo\u{1b}", "Two two\nthree"),
        ("lcw_", "O_ two\nthree"),
        // On the last letter of a word, only that one.
        ("ecw_", "On_ two\nthree"),
        ("c2w_", "_\nthree"),
        ("wciw_", "One _\nthree"),
        ("wcc_", "_\nthree"),
        ("wc$_", "One _\nthree"),
        ("cj_", "_"),
        ("wcb_", "_two\nthree"),
    ] {
        assert_eq!(text_after("One two\nthree", keys), expected, "{keys}");
    }
}

#[test]
fn what_was_deleted_or_copied_can_be_put_elsewhere() {
    let text = "One two\nthree";
    for (keys, expected) in [
        ("ddp", "three\n|One two"),
        ("jddP", "|three\nOne two"),
        ("yyp", "One two\n|One two\nthree"),
        ("Y2p", "One two\n|One two\nOne two\nthree"),
        ("yjGp", "One two\nthree\n|One two\nthree"),
        ("dwwp", "two\ntOne| hree"),
        ("yw$p", "One twoOne| \nthree"),
        ("xp", "n|Oe two\nthree"),
        ("ywP", "One| One two\nthree"),
    ] {
        assert_eq!(place_after(text, keys), expected, "{keys}");
    }
    let mut ui = with_text(text);
    ui.key(ESC);
    ui.keys("p");
    assert!(ui.shows("Nothing is deleted or copied yet."));
}

#[test]
fn nothing_gets_lost() {
    let text = "One two\nthree";
    let redo = REDO.to_string();
    for (keys, expected) in [
        ("ddu".to_string(), text),
        ("ddddu".into(), "three"),
        ("dddd2u".into(), text),
        ("ddddddu".into(), "three"),
        (format!("dddduu{redo}"), "three"),
        (format!("ddu{redo}"), "three"),
        // What was typed in one go is one change, with what it began with.
        ("cwFour five\u{1b}u".into(), text),
        ("ofour\nfive\u{1b}u".into(), text),
        ("Afour\u{1b}Afive\u{1b}u".into(), "One twofour\nthree"),
        // Moving is no change.
        ("xwjlu".into(), text),
    ] {
        assert_eq!(text_after(text, &keys), expected, "{keys:?}");
    }

    // Also what was typed before the first Esc.
    let mut ui = form();
    ui.keys("Hello");
    ui.key(ESC);
    ui.keys("u");
    assert!(ui.shows("Markdown. Type @"), "{}", ui.text());
    ui.keys("u");
    assert!(ui.shows("There is nothing to undo."));
    ui.ctrl('r');
    ui.ctrl('r');
    assert!(ui.shows("There is nothing to redo."));
    assert_eq!(text_of(&mut ui), "Hello");
}

#[test]
fn one_letter_can_be_replaced() {
    assert_eq!(place_after("One\ntwo", "rA"), "|Ane\ntwo");
    assert_eq!(place_after("One\ntwo", "2rA"), "A|Ae\ntwo");
    assert_eq!(place_after("One\ntwo", "9rA"), "|One\ntwo");
}

/// An emoji or a letter with an accent is one letter, however many parts it has.
#[test]
fn letters_stay_whole() {
    let text = "Zoë 👩‍👩‍👧 漢字";
    assert_eq!(place_after(text, "wx"), "Zoë | 漢字");
    assert_eq!(place_after(text, "ex"), "Zo| 👩‍👩‍👧 漢字");
    assert_eq!(place_after(text, "$x"), "Zoë 👩‍👩‍👧 |漢");
}

#[test]
fn keys_that_wait_for_more_show_and_end_with_esc() {
    let mut ui = with_text("One two");
    ui.key(ESC);
    ui.keys("2d");
    assert!(ui.shows("NAVIGATION 2d"), "{}", ui.text());
    ui.key(ESC);
    assert!(is_open(&ui) && !ui.shows("NAVIGATION 2d"), "{}", ui.text());
    ui.keys("0w");
    ui.keys("i|");
    assert_eq!(text_of(&mut ui), "One |two");
}

#[test]
fn zz_and_wq_send() {
    for keys in ["ZZ", ":wq\n", ":x\n"] {
        let mut ui = with_text("One");
        ui.key(ESC);
        let (last, before) = keys.split_at(keys.len() - 1);
        press(&mut ui, last);
        let effects = if before == "\n" {
            ui.key(ENTER)
        } else {
            ui.keys(before)
        };
        let PostRequest::Send { post, .. } = asked(&effects).1 else {
            panic!("{keys:?} sends");
        };
        assert_eq!(post.input.text, "One");
    }
}

/// Who knows Vim presses it all the time, and colleagues would read half a comment.
#[test]
fn w_only_says_that_the_draft_is_kept() {
    let mut ui = form();
    press(&mut ui, "One\u{1b}:w");
    assert!(ui.shows(":w"), "{}", ui.text());
    let (ask, request) = asked(&ui.key(ENTER));
    assert!(matches!(request, PostRequest::Keep(_)), "{request:?}");
    // Not before the engine has it.
    assert!(!ui.shows(KEPT) && ui.shows("Saving..."), "{}", ui.text());
    kept(&mut ui, ask);
    assert!(ui.shows(KEPT), "{}", ui.text());
    // Nothing is new since.
    press(&mut ui, "h:w");
    assert_eq!(ui.key(ENTER), []);
    assert!(ui.shows(KEPT), "{}", ui.text());

    let mut ui = with_text("One");
    press(&mut ui, "\u{1b}:w\n");
    assert!(ui.shows("There is nothing to keep yet."), "{}", ui.text());
}

#[test]
fn w_says_if_the_draft_isnt_kept() {
    let mut ui = form();
    press(&mut ui, "One\u{1b}:w");
    let (ask, _) = asked(&ui.key(ENTER));
    let why = "The disk is full.".to_string();
    answer(&mut ui, ask, PostAnswer::NotSent { id: ID, why });
    assert!(ui.shows("The disk is full."), "{}", ui.text());
    assert!(!ui.shows(KEPT) && !ui.shows("Saving..."), "{}", ui.text());

    ui.app.on_disconnect();
    press(&mut ui, ":w\n");
    assert!(ui.shows("the last words aren't saved"), "{}", ui.text());
    assert!(!ui.shows(KEPT), "{}", ui.text());
}

#[test]
fn q_closes_and_with_an_exclamation_mark_it_throws_away() {
    let mut ui = form();
    press(&mut ui, "One\u{1b}:q\n");
    assert!(!is_open(&ui), "{}", ui.text());

    for keys in [":q!\n", "ZQ"] {
        let mut ui = form();
        press(&mut ui, "One\u{1b}");
        press(&mut ui, keys);
        assert!(ui.shows("Throw this text away?"), "{keys:?}");
    }
}

#[test]
fn another_command_names_those_that_there_are() {
    let mut ui = with_text("One");
    press(&mut ui, "\u{1b}:board\n");
    let says = "Here, :wq sends, :q closes and :q! throws away.";
    assert!(ui.shows(says), "{}", ui.text());
    // Esc or Backspace takes the command back, and the form stays.
    press(&mut ui, ":wq\u{1b}");
    assert!(is_open(&ui) && !ui.shows(":wq"), "{}", ui.text());
    press(&mut ui, ":");
    ui.key(BACKSPACE);
    assert!(ui.shows("NAVIGATION"), "{}", ui.text());
}

/// A mention isn't offered while the letters are commands.
#[test]
fn names_are_only_offered_while_typing() {
    let mut ui = with_text("Ask @le x");
    ui.key(ESC);
    ui.keys("h");
    assert!(!ui.shows("Lena Brandt"), "{}", ui.text());
    ui.keys("i");
    assert!(ui.shows("Lena Brandt"), "{}", ui.text());
}

#[test]
fn a_pasted_text_goes_in_and_can_be_taken_back() {
    let mut ui = with_text("One");
    ui.key(ESC);
    ui.buffer();
    ui.app.on_paste("dd ZZ ");
    assert!(ui.shows("Onedd ZZ "), "{}", ui.text());
    ui.keys("u");
    assert_eq!(text_of(&mut ui), "One");
}

/// The form for time has fields besides the text, so there `Esc` closes as before.
#[test]
fn the_form_for_time_closes_at_once() {
    let mut page = page(PostKind::Time);
    page.input.started = "2026-03-10 13:00".into();
    let mut ui = form_with(page);
    ui.key(TAB);
    ui.key(TAB);
    ui.keys("Tests");
    ui.key(ESC);
    assert!(!ui.shows("Log time on"), "{}", ui.text());
}

#[test]
fn the_last_line_fits_into_a_small_window() {
    let mut ui = with_text("One");
    ui.size = (80, 24);
    assert!(ui.shows("Esc Stop typing   Ctrl+e Editor   Ctrl+x Throw away"));
    ui.key(ESC);
    let hints = "NAVIGATION   i Type   Ctrl+s Send   Esc Close   u Undo   Ctrl+e Editor  ";
    assert!(ui.shows(hints), "{}", ui.text());
}
