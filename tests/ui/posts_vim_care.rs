//! Vim's keys in the text of a comment, where a key could do harm or something else than in Vim.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::domain::*;
use cruisectl::ui::app::Effect;
use cruisectl::ui::editor::Edited;

use super::detail_support;
use super::posts_support::*;
use super::posts_vim::*;
use super::support::*;

const NOT_TYPING: &str = "You aren't typing. Press i to type, or u to take back the last change.";
const EMPTIED: &str = "The text is empty now. Throw the draft away?";

fn with(ui: &mut Ui, modifiers: KeyModifiers, key: char) -> Vec<Effect> {
    ui.buffer();
    let at = now() + std::time::Duration::from_secs(1);
    ui.app
        .on_key(KeyEvent::new(KeyCode::Char(key), modifiers), at)
}

fn paste(ui: &mut Ui, text: &str) {
    ui.buffer();
    ui.app.on_paste(text);
}

/// What the user's editor left.
fn edited(ui: &mut Ui, text: &str) {
    ui.ctrl('e');
    ui.app.on_edited(Edited {
        text: Some(text.into()),
        ..Edited::default()
    });
}

/// The hint for `u` stands there right after the first `Esc`.
#[test]
fn an_emptied_text_isnt_lost_with_esc() {
    for keys in ["ggcG", "cc", "S", "ddi", "u", "dd"] {
        for saved in [false, true] {
            let mut ui = if saved { with_text("One") } else { form() };
            if !saved {
                ui.keys("One");
            }
            press(&mut ui, "\u{1b}");
            if saved && keys == "u" {
                continue;
            }
            press(&mut ui, keys);
            if ui.shows("TYPING") {
                ui.key(ESC);
                assert!(ui.shows("NAVIGATION"), "{keys}: {}", ui.text());
            }
            assert_eq!(ui.key(ESC), [], "{keys}: nothing is saved over the draft");
            assert!(ui.shows(EMPTIED), "{keys}: {}", ui.text());
            ui.keys("n");
            assert!(is_open(&ui), "{keys}: {}", ui.text());
            press(&mut ui, if keys == "u" { "\u{12}" } else { "u" });
            assert_eq!(text_of(&mut ui), "One", "{keys}");
        }
    }
}

#[test]
fn an_emptied_text_is_thrown_away_after_a_yes() {
    for keys in ["\u{1b}", ":q\n"] {
        let mut ui = with_text("One");
        press(&mut ui, "\u{1b}dd");
        press(&mut ui, keys);
        assert!(ui.shows(EMPTIED), "{keys:?}: {}", ui.text());
        let effects = ui.keys("y");
        assert!(!is_open(&ui), "{}", ui.text());
        assert!(!ui.bottom().contains("Kept"), "{}", ui.bottom());
        let PostRequest::Drop { .. } = asked(&effects[effects.len() - 1..]).1 else {
            panic!("{keys:?} throws it away");
        };
    }
}

/// Nothing was ever there that could be kept.
#[test]
fn a_text_that_was_typed_and_deleted_is_not_called_kept() {
    let mut ui = form();
    ui.keys("O");
    ui.key(BACKSPACE);
    ui.key(ESC);
    assert!(!is_open(&ui), "{}", ui.text());
    assert!(!ui.bottom().contains("Kept"), "{}", ui.bottom());
}

#[test]
fn u_says_how_the_text_comes_back() {
    let mut ui = form();
    press(&mut ui, "One\u{1b}u");
    let says = "Taken back. Ctrl+r brings it back.";
    assert!(ui.shows(says), "{}", ui.text());
    ui.ctrl('r');
    assert!(!ui.shows(says), "{}", ui.text());
    assert_eq!(text_of(&mut ui), "One");
}

/// Without the engine, that key begins it anew.
#[test]
fn u_doesnt_promise_ctrl_r_without_the_engine() {
    let mut ui = form();
    press(&mut ui, "One\u{1b}");
    ui.app.on_disconnect();
    ui.keys("u");
    assert!(!ui.shows("Ctrl+r brings"), "{}", ui.text());
}

/// Many terminals send `Esc` and a quick letter as `Alt` with this letter.
#[test]
fn alt_with_a_letter_is_esc_and_the_letter() {
    let mut ui = with_text("One two");
    with(&mut ui, KeyModifiers::ALT, 'b');
    ui.keys("cwthree");
    assert_eq!(text_of(&mut ui), "One three");

    // It also ends what is unfinished, but never closes the form.
    let mut ui = with_text("One two");
    press(&mut ui, "\u{1b}2d");
    with(&mut ui, KeyModifiers::ALT, 'b');
    with(&mut ui, KeyModifiers::ALT, 'b');
    ui.keys("i|");
    assert_eq!(text_of(&mut ui), "|One two");

    let mut ui = with_text("One two");
    with(&mut ui, KeyModifiers::ALT, ':');
    ui.keys("w");
    assert!(ui.shows(":w "), "{}", ui.text());
    with(&mut ui, KeyModifiers::ALT | KeyModifiers::SHIFT, 'b');
    ui.keys("i|");
    assert_eq!(text_of(&mut ui), "One |two");

    // Nothing was typed yet, so the Esc closes, and the letter is for nobody.
    let mut ui = form();
    with(&mut ui, KeyModifiers::ALT, 'x');
    assert!(!is_open(&ui) && !ui.shows("Throw"), "{}", ui.text());
}

#[test]
fn the_form_for_time_leaves_alt_and_ctrl_alone() {
    let mut page = page(PostKind::Time);
    page.input.started = "2026-03-10 13:00".into();
    let mut ui = form_with(page);
    with(&mut ui, KeyModifiers::ALT, 'b');
    with(&mut ui, KeyModifiers::CONTROL, 'c');
    assert!(ui.shows("Log time on"), "{}", ui.text());
}

#[test]
fn ctrl_c_and_ctrl_bracket_end_typing_as_esc_does() {
    for key in ['[', 'c'] {
        let mut ui = with_text("One two");
        ui.ctrl(key);
        assert!(ui.shows("NAVIGATION"), "{key}: {}", ui.text());
        ui.keys("2d");
        ui.ctrl(key);
        assert!(!ui.shows("NAVIGATION 2d"), "{key}: {}", ui.text());
        ui.keys(":wq");
        ui.ctrl(key);
        assert!(!ui.shows(":wq"), "{key}: {}", ui.text());
        assert!(is_open(&ui), "{key}: {}", ui.text());
    }
    let mut ui = form();
    ui.ctrl('c');
    assert!(is_open(&ui), "{}", ui.text());
    // With nothing left to end, only the key that is Esc closes.
    let mut ui = with_text("One");
    ui.key(ESC);
    ui.ctrl('c');
    assert!(is_open(&ui), "{}", ui.text());
    assert!(ui.bottom().contains("to quit"), "{}", ui.bottom());
    ui.ctrl('[');
    assert!(!is_open(&ui), "{}", ui.text());
}

/// In Vim, a letter belongs to them. Here it would do something by itself.
#[test]
fn keys_that_dont_work_here_take_their_letter_along() {
    let text = "One two\nthree four";
    for keys in [
        "mx", "'a", "`a", "\"a", "@a", "qa", "zt", "[p", "]p", ">ip", ">>", "<ap", "==", "gUiw",
        "guu", "g~iw", "gqip", "viw", "vfx", "Vd", "v2w", "d'a", "2>>",
    ] {
        let mut ui = with_text(text);
        press(&mut ui, "\u{1b}gg0");
        press(&mut ui, keys);
        assert!(ui.shows("NAVIGATION  "), "{keys}: {}", ui.text());
        let says = ui.shows(NOT_TYPING) || ui.shows("There is no selecting here.");
        assert!(says, "{keys}: {}", ui.text());
        ui.keys("i|");
        assert_eq!(text_of(&mut ui), "|One two\nthree four", "{keys}");
    }
    // It says so at once.
    let mut ui = with_text(text);
    press(&mut ui, "\u{1b}v");
    let says = "There is no selecting here. d, c and y take a move, such as dw.";
    assert!(ui.shows(says), "{}", ui.text());
    assert!(ui.shows("NAVIGATION v"), "{}", ui.text());
}

/// In Vim it replaces letter after letter, until `Esc`.
#[test]
fn all_letters_behind_a_big_r_do_nothing() {
    let mut ui = with_text("One two\nthree");
    press(&mut ui, "\u{1b}gg0Rhello:wq\nZZ dd");
    ui.ctrl('d');
    ui.key(KeyCode::Down);
    let says = "R does nothing here. Press Esc to go on.";
    assert!(ui.shows(says), "{}", ui.text());
    assert!(ui.shows("NAVIGATION R  "), "{}", ui.text());
    press(&mut ui, "\u{1b}i|");
    assert_eq!(text_of(&mut ui), "|One two\nthree");
}

#[test]
fn gi_types_and_g_with_a_big_i_does_so_in_the_first_column() {
    assert_eq!(place_after("  One two", "2wgix\u{1b}"), "  One |xtwo");
    assert_eq!(place_after("  One two", "wgIx\u{1b}"), "|x  One two");
}

#[test]
fn a_search_is_typed_in_the_last_line_and_changes_nothing() {
    for keys in ["/word", "?word", "d/word"] {
        let mut ui = with_text("One two");
        press(&mut ui, "\u{1b}0");
        press(&mut ui, keys);
        assert!(ui.shows(keys.trim_start_matches('d')), "{}", ui.text());
        ui.key(ENTER);
        let says = "There is no search here. f and a letter goes to that letter in the line.";
        assert!(ui.shows(says), "{}", ui.text());
        ui.keys("i|");
        assert_eq!(text_of(&mut ui), "|One two", "{keys}");
    }
}

#[test]
fn f_and_t_go_to_a_letter_in_the_line() {
    assert_places(
        "One two (three)\nfour five",
        &[
            ("fe", "On|e two (three)\nfour five"),
            ("2fe", "One two (thr|ee)\nfour five"),
            ("9fe", "|One two (three)\nfour five"),
            ("te", "O|ne two (three)\nfour five"),
            ("2te", "One two (th|ree)\nfour five"),
            ("f ", "One| two (three)\nfour five"),
            ("ff", "|One two (three)\nfour five"),
            ("$Fe", "One two (thre|e)\nfour five"),
            ("$2Fe", "One two (thr|ee)\nfour five"),
            ("$Te", "One two (three|)\nfour five"),
            ("dfe", "| two (three)\nfour five"),
            ("dte", "|e two (three)\nfour five"),
            ("d2fe", "|e)\nfour five"),
            ("$dFe", "One two (thre|)\nfour five"),
            ("$dTe", "One two (three|)\nfour five"),
            ("cfeX\u{1b}", "|X two (three)\nfour five"),
            ("ctwX\u{1b}", "|Xwo (three)\nfour five"),
            // There is no such letter, so typing doesn't begin.
            ("cfz", "|One two (three)\nfour five"),
        ],
    );
    assert_eq!(place_after("Zoë 漢字 da", "f字x"), "Zoë 漢| da");
}

#[test]
fn only_a_letter_can_take_the_place_of_another() {
    for key in [
        KeyCode::Left,
        KeyCode::Delete,
        BACKSPACE,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::Up,
        ENTER,
        TAB,
    ] {
        for before in ["r", "f"] {
            let mut ui = with_text("One two");
            press(&mut ui, "\u{1b}0");
            press(&mut ui, before);
            ui.key(key);
            assert!(!ui.shows("NAVIGATION r"), "{key:?}: {}", ui.text());
            ui.keys("i|");
            assert_eq!(text_of(&mut ui), "|One two", "{before} {key:?}");
        }
    }
    assert_eq!(place_after("One two", "r "), "| ne two");
}

/// The cursor stands on the last letter after `Esc`, and the user means the place behind it.
#[test]
fn a_pasted_text_goes_behind_the_letter() {
    for (text, keys, expected) in [
        ("See ", "", "See LIN|K"),
        ("See", "", "SeeLIN|K"),
        ("One two", "0", "LIN|KOne two"),
        ("One two", "0w", "One tLIN|Kwo"),
        ("One\n", "", "One\nLIN|K"),
    ] {
        let mut ui = with_text(text);
        ui.key(ESC);
        ui.keys(keys);
        paste(&mut ui, "LINK");
        ui.keys("i|");
        assert_eq!(text_of(&mut ui), expected, "{text:?} {keys}");
    }
}

/// Compared with Vim 9.
#[test]
fn whole_paragraphs_keep_the_line_between_them() {
    let text = "One two\nfour five\n\nsix, seven\neight";
    for (keys, expected) in [
        ("c}X\u{1b}", "|X\n\nsix, seven\neight"),
        ("wc}X\u{1b}", "One |X\n\nsix, seven\neight"),
        ("d}", "|\nsix, seven\neight"),
        ("wd}", "One| \n\nsix, seven\neight"),
        ("jd}", "One two\n|\nsix, seven\neight"),
        ("4Gd{", "One two\nfour five\n|six, seven\neight"),
        ("4Gwd{", "One two\nfour five\n|, seven\neight"),
        ("d2}", "|"),
        ("4Gdb", "One two\nfour five\n|six, seven\neight"),
        ("jdb", "One| \nfour five\n\nsix, seven\neight"),
    ] {
        assert_eq!(place_after(text, keys), expected, "{keys}");
    }
}

/// Compared with Vim 9.
#[test]
fn numbers_work_with_whole_words_too() {
    let text = "One two (three)\nfour";
    for (keys, expected) in [
        ("d2aw", "|(three)\nfour"),
        ("2daw", "|(three)\nfour"),
        ("d2iw", "|two (three)\nfour"),
        ("d3iw", "| (three)\nfour"),
        ("wd2iW", "One |(three)\nfour"),
        ("d2aW", "|(three)\nfour"),
        ("3wd2aw", "One two |(\nfour"),
        ("wd2aW", "On|e\nfour"),
        ("c2awX\u{1b}", "|X(three)\nfour"),
        // Not further than the line.
        ("d9aw", "|\nfour"),
    ] {
        assert_eq!(place_after(text, keys), expected, "{keys}");
    }
}

/// Compared with Vim 9.
#[test]
fn deleting_whole_lines_leaves_no_empty_one() {
    let text = "One two\nfour five\n\nsix";
    for (keys, expected) in [
        ("2D", "|\nsix"),
        ("2d$", "|\nsix"),
        ("w2D", "One| \n\nsix"),
        ("j2D", "One two\n|six"),
        ("9D", "|"),
        // Changing leaves one to type in.
        ("2CX\u{1b}", "|X\n\nsix"),
        ("D", "|\nfour five\n\nsix"),
    ] {
        assert_eq!(place_after(text, keys), expected, "{keys}");
    }
}

#[test]
fn gj_and_gk_go_through_the_rows_as_j_and_k_do() {
    let long = "word ".repeat(60);
    let long = long.trim_end();
    for (one, other) in [
        ("gj", "j"),
        ("2gj", "2j"),
        ("gjgk", "jk"),
        ("4lgjgj", "4ljj"),
    ] {
        assert_eq!(place_after(long, one), place_after(long, other), "{one}");
    }
    assert_ne!(place_after(long, "gj"), place_after(long, ""));
}

/// The words before the editor came are a step of their own.
#[test]
fn a_text_from_the_editor_can_be_taken_back() {
    let mut ui = with_text("one\ntwo");
    press(&mut ui, "\u{1b}ggccNEW");
    edited(&mut ui, "Edited");
    press(&mut ui, "\u{1b}u");
    assert!(ui.shows("NEW") && !ui.shows("Edited"), "{}", ui.text());
    ui.keys("u");
    assert_eq!(text_of(&mut ui), "one\ntwo");

    // Also if the letters were commands before.
    let mut ui = with_text("one");
    ui.key(ESC);
    edited(&mut ui, "Edited");
    assert!(ui.shows("NAVIGATION"), "{}", ui.text());
    ui.keys("u");
    assert_eq!(text_of(&mut ui), "one");
}

#[test]
fn a_new_change_ends_the_way_forward() {
    let mut ui = with_text("One two");
    press(&mut ui, "\u{1b}0xux");
    ui.ctrl('r');
    assert!(ui.shows("There is nothing to redo."), "{}", ui.text());
}

#[test]
fn a_hundred_changes_can_be_taken_back() {
    let text = "x".repeat(150);
    let mut ui = with_text(&text);
    press(&mut ui, "\u{1b}0");
    ui.keys(&"x".repeat(130));
    ui.keys("999u");
    assert_eq!(text_of(&mut ui).len(), 120);
}

#[test]
fn a_number_cant_make_the_text_endless() {
    let text = "word ".repeat(100);
    let mut ui = with_text(&text);
    press(&mut ui, "\u{1b}yy999p");
    assert!(ui.shows("That would be too long."), "{}", ui.text());
    assert_eq!(text_of(&mut ui), text);
}

#[test]
fn a_paste_goes_into_the_command_that_is_typed() {
    let mut ui = with_text("One");
    press(&mut ui, "\u{1b}:");
    paste(&mut ui, "wq");
    assert!(ui.shows(":wq "), "{}", ui.text());
    ui.key(ESC);
    assert_eq!(text_of(&mut ui), "One");
}

#[test]
fn q_keeps_the_draft_without_a_question() {
    let mut ui = form();
    press(&mut ui, "One\u{1b}:q");
    let (ask, request) = asked(&ui.key(ENTER));
    assert!(matches!(request, PostRequest::Keep(_)), "{request:?}");
    assert!(!ui.shows("Throw"), "{}", ui.text());
    kept(&mut ui, ask);
    assert!(ui.bottom().contains("Kept as a draft"), "{}", ui.bottom());
}

#[test]
fn w_tries_again_after_it_failed() {
    let mut ui = form();
    press(&mut ui, "One\u{1b}:w");
    let (ask, _) = asked(&ui.key(ENTER));
    let why = "The disk is full.".to_string();
    answer(&mut ui, ask, PostAnswer::NotSent { id: ID, why });
    press(&mut ui, ":w");
    let (_, request) = asked(&ui.key(ENTER));
    assert!(matches!(request, PostRequest::Keep(_)), "{request:?}");
}

/// Nothing can be saved or thrown away then.
#[test]
fn an_emptied_text_stays_open_without_the_engine() {
    let mut ui = with_text("One");
    press(&mut ui, "\u{1b}dd");
    ui.app.on_disconnect();
    ui.key(ESC);
    assert!(is_open(&ui) && !ui.shows(EMPTIED), "{}", ui.text());
    assert!(ui.shows("the last words aren't saved"), "{}", ui.text());
}

/// There is nothing to end while a comment is on its way.
#[test]
fn ctrl_c_says_how_to_quit_while_a_comment_is_sent() {
    let mut ui = with_text("One");
    ui.ctrl('s');
    ui.ctrl('c');
    assert!(ui.bottom().contains("to quit"), "{}", ui.bottom());
}

/// The disk was full, and the engine has the text only as long as it runs.
#[test]
fn w_saves_again_what_isnt_on_the_disk() {
    let mut ui = form();
    press(&mut ui, "It works offline.\u{1b}:w");
    let (ask, _) = asked(&ui.key(ENTER));
    kept(&mut ui, ask);
    let mut data = unsent(PostStage::Writing);
    data.posts[0].is_on_disk = false;
    detail_support::show(&mut ui, data);
    press(&mut ui, ":w");
    let (_, request) = asked(&ui.key(ENTER));
    assert!(matches!(request, PostRequest::Keep(_)), "{request:?}");
}

#[test]
fn a_hint_without_room_is_left_out_whole() {
    let mut ui = with_text("One");
    ui.key(ESC);
    for width in 80..130 {
        ui.size = (width, 24);
        let text = ui.text();
        let line = text.lines().find(|line| line.contains("NAVIGATION"));
        let line = line.expect("the keys");
        let hints = ["Type", "Send", "Close", "Undo", "Editor", "Throw away"];
        let line = line.trim_end_matches([' ', '│']);
        let last = hints.iter().any(|hint| line.ends_with(hint));
        assert!(last, "{width}: {line}");
    }
}
