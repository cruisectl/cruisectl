//! Which pane has the keys, and one key to the pane beside it.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::{App, Outer};
use cruisectl::ui::keymap::KeyMap;

use super::split_support::*;
use super::support::*;

impl Split {
    fn alt(&mut self, key: char) {
        let event = KeyEvent::new(KeyCode::Char(key), KeyModifiers::ALT);
        let effects = self.ui.app.on_key(event, now());
        self.take(effects);
        self.tick();
    }

    /// The program around cruisectl can do this.
    fn inside(&mut self, outer: Outer) {
        let size = self.ui.size;
        let app = std::mem::replace(&mut self.ui, Ui::fresh()).app;
        self.ui = Ui::with(app.with_outer(outer));
        self.ui.size = size;
    }
}

#[test]
fn one_thick_line_stands_above_the_pane_with_the_keys() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    assert_eq!(thick(&split), ["shell in bravo"], "{}", split.ui.text());
    split.window("h");
    assert_eq!(thick(&split), ["shell in alpha"], "{}", split.ui.text());
    split.keys("i");
    assert_eq!(thick(&split), ["shell in alpha"], "{}", split.ui.text());
    split.ctrl('q');
    split.list_beside('v');
    assert_eq!(thick(&split), ["Sessions"], "{}", split.ui.text());
    assert!(!split.ui.shows("NAV"), "{}", split.ui.text());
}

/// The question has the keys then.
#[test]
fn while_a_question_or_the_menu_is_open_no_pane_has_a_thick_line() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.window("v");
    assert_eq!(thick(&split), ["What opens on the right?"]);
    split.key(ESC);
    split.keys(" ");
    let titles = thick(&split);
    assert_eq!(titles, ["Menu for shell in bravo"]);
    split.key(ESC);
    assert_eq!(thick(&split), ["shell in bravo"]);
}

#[test]
fn the_last_row_says_whom_you_are_typing_to() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    assert!(!split.ui.shows("TYPING"), "{}", split.ui.text());
    split.keys("i");
    let row = split.ui.hints();
    let wanted = " TYPING to shell in bravo   Ctrl+q Stop typing   Alt+h Left";
    assert!(row.starts_with(wanted), "{row}");
    split.window("h");
    assert_eq!(split.typed().len(), 1, "Ctrl+w is for the program");

    // Alone too, with nowhere to go.
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.keys("i");
    let row = split.ui.hints();
    let wanted = " TYPING to shell in alpha   Ctrl+q Stop typing";
    assert!(row.starts_with(wanted) && !row.contains("Alt"), "{row}");
}

#[test]
fn the_way_out_has_room_beside_a_long_name() {
    let mut split = Split::columns((80, 24), &["alpha"]);
    let mut data = with_shells(6);
    data.shells[0].folder = format!("/work/{}", "long-name-".repeat(12)).into();
    split.ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    split.tick();
    split.keys("i");
    let row = split.ui.hints();
    assert!(row.contains("TYPING to shell in long-name-"), "{row}");
    assert!(
        row.contains("… ") && row.contains("Ctrl+q Stop typing"),
        "{row}"
    );
}

/// A hint gives way to a name that says too little without its end.
#[test]
fn a_name_has_room_beside_the_keys_for_two_panes() {
    let mut split = Split::columns((80, 40), &["alpha"]);
    split.beside('s', "bravo");
    split.beside('s', "coral");
    split.window("k");
    split.keys("i");
    let row = split.ui.hints();
    let wanted = " TYPING to shell in bravo   Ctrl+q Stop typing   Alt+j Below   Alt+k Above";
    assert!(row.starts_with(wanted), "{row}");

    let mut data = with_shells(6);
    data.shells[1].folder = format!("/work/{}", "long-name-".repeat(12)).into();
    split.ui.app.on_message(ToUi::Snapshot(Box::new(data)));
    split.tick();
    let row = split.ui.hints();
    assert!(row.contains("TYPING to shell in long-name-long"), "{row}");
    assert!(
        row.contains("…   Ctrl+q Stop typing   Alt+j Below"),
        "{row}"
    );
    assert!(!row.contains("Alt+k"), "{row}");
}

#[test]
fn alt_and_a_direction_goes_to_that_pane_also_while_typing() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.keys("ia");
    split.alt('h');
    split.keys("b");
    split.alt('l');
    split.keys("c");
    assert_eq!(split.typed(), text_of(&[("alpha", "b"), ("bravo", "ac")]));

    split.ctrl('q');
    split.alt('h');
    assert_eq!(thick(&split), ["shell in alpha"]);
    split.beside('s', "coral");
    split.keys("i");
    split.alt('k');
    split.keys("d");
    split.alt('j');
    split.keys("e");
    assert_eq!(split.typed(), text_of(&[("alpha", "d"), ("coral", "e")]));
}

/// The list has nothing to type into.
#[test]
fn going_to_the_list_ends_typing() {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.list_beside('v');
    split.window("h");
    split.keys("i");
    assert!(
        split.ui.hints().contains("Alt+l List"),
        "{}",
        split.ui.hints()
    );
    split.alt('l');
    assert!(!split.ui.shows("TYPING"), "{}", split.ui.text());
    assert_eq!(thick(&split), ["Sessions"]);
    split.keys("j");
    assert_eq!(split.typed(), text_of(&[]));
}

/// Letters are commands there, so nobody types on.
#[test]
fn the_hint_says_where_a_story_is() {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.list_beside('v');
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    split.window("h");
    split.keys("i");
    let row = split.ui.hints();
    assert!(row.contains("Alt+l Story"), "{row}");
}

/// The mouse can do it too.
#[test]
fn a_click_on_the_hint_goes_there() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.keys("i");
    let effects = split.ui.click("Alt+h Left");
    split.take(effects);
    split.tick();
    split.keys("x");
    assert_eq!(split.typed(), text_of(&[("alpha", "x")]));
}

#[test]
fn where_no_pane_is_nothing_reaches_the_program() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.keys("i");
    split.alt('l');
    assert!(split.ui.shows("There is no pane there."));
    assert!(split.ui.shows("TYPING to shell in bravo"));
    assert_eq!(split.typed(), text_of(&[]));
}

/// Shells and editors have a use for these keys.
#[test]
fn with_one_pane_on_show_the_program_gets_these_keys() {
    let esc_h = text_of(&[("bravo", "M-h")]);

    let mut full = Split::columns(LARGE, &["alpha", "bravo"]);
    full.window("z");
    full.keys("i");
    full.alt('h');
    assert_eq!(full.typed(), esc_h);

    let mut narrow = Split::columns((80, 24), &["alpha", "bravo"]);
    narrow.keys("i");
    assert!(!narrow.ui.hints().contains("Alt"), "{}", narrow.ui.hints());
    narrow.alt('h');
    assert_eq!(narrow.typed(), esc_h);
}

/// tmux makes that of an `Esc` with an `h` soon after it, and the program needs the `Esc`.
#[test]
fn where_esc_and_a_letter_look_the_same_the_program_gets_them() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    let tmux = Outer {
        joins_escape: true,
        ..Outer::default()
    };
    split.inside(tmux.clone());
    split.keys("i");
    assert!(!split.ui.hints().contains("Alt"), "{}", split.ui.hints());
    split.alt('h');
    assert_eq!(split.typed(), text_of(&[("bravo", "M-h")]));
    split.ctrl('q');
    split.alt('h');
    assert_eq!(thick(&split), ["shell in alpha"], "no program needs it");

    // With exact keys, nothing looks the same.
    split.inside(Outer {
        has_exact_keys: true,
        ..tmux
    });
    split.keys("i");
    split.alt('l');
    assert_eq!(thick(&split), ["shell in bravo"]);
}

/// Zellij goes to its own panes with these keys. Locked, it lets them through.
#[test]
fn keys_that_zellij_takes_are_not_shown_but_work() {
    let zellij = Outer {
        takes_alt: true,
        ..Outer::default()
    };
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.inside(zellij.clone());
    split.keys("i");
    assert!(!split.ui.hints().contains("Alt"), "{}", split.ui.hints());
    split.alt('h');
    split.keys("x");
    assert_eq!(split.typed(), text_of(&[("alpha", "x")]));

    // Whoever sets a key knows that it arrives.
    for (own, shown) in [("alt+b", "Alt+b Left"), ("alt+h", "Alt+h Left")] {
        let mut split = typing_with_left_on(own);
        split.inside(zellij.clone());
        assert!(split.ui.hints().contains(shown), "{}", split.ui.hints());
    }
}

/// Types in the right one of two shells, with this key for the pane on the left.
fn typing_with_left_on(key: &str) -> Split {
    let own = [("pane_left".to_string(), vec![key.to_string()])];
    let keymap = KeyMap::with(&own.into()).expect("valid keys");
    let mut ui = Ui::with(App::new(keymap));
    ui.size = LARGE;
    ui.app.on_message(same_version());
    ui.app.on_message(ToUi::Snapshot(Box::new(with_shells(6))));
    let mut split = Split::of(ui);
    split.open("alpha");
    split.beside('v', "bravo");
    split.keys("i");
    split
}

/// Anything without `Alt` is for the program.
#[test]
fn keys_of_your_own_with_alt_work_while_typing() {
    let mut split = typing_with_left_on("alt+b");
    assert!(
        split.ui.hints().contains("Alt+b Left"),
        "{}",
        split.ui.hints()
    );
    split.alt('h');
    split.alt('b');
    split.keys("x");
    assert_eq!(split.typed(), text_of(&[("alpha", "x"), ("bravo", "M-h")]));

    let mut split = typing_with_left_on("%");
    assert!(!split.ui.hints().contains("Left"), "{}", split.ui.hints());
    split.keys("%");
    assert_eq!(split.typed(), text_of(&[("bravo", "%")]));
}
