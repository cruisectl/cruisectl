//! `F2` sends a form where the terminal or Zellij keeps `Ctrl+s` for itself.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use cruisectl::ui::app::Effect;

use super::new_story::filled;
use super::support::*;
use super::{new_story_support, posts_support, starting};

const F2: KeyCode = KeyCode::F(2);

#[test]
fn f2_sends_a_form_like_ctrl_s() {
    let story = |send: fn(&mut Ui) -> Vec<Effect>| new_story_support::typed(&send(&mut filled()));
    assert_eq!(story(|ui| ui.key(F2)), story(|ui| ui.ctrl('s')));

    let comment = |send: fn(&mut Ui) -> Vec<Effect>| {
        let mut ui = posts_support::form();
        ui.keys("Looks good");
        posts_support::typed(&send(&mut ui)).input
    };
    assert_eq!(comment(|ui| ui.key(F2)), comment(|ui| ui.ctrl('s')));

    starting::starts(&starting::form().key(F2));
}

#[test]
fn f2_does_nothing_else() {
    let mut ui = Ui::demo();
    let before = ui.text();
    assert_eq!(ui.key(F2), []);
    assert_eq!(ui.text(), before);

    let mut ui = filled();
    let ctrl_f2 = KeyEvent::new(F2, KeyModifiers::CONTROL);
    assert_eq!(ui.app.on_key(ctrl_f2, now()), []);
}

#[test]
fn in_zellij_a_form_says_which_key_sends() {
    const ADVICE: &str = "If Zellij keeps Ctrl+s for itself, press F2.";
    let mut ui = new_story_support::form();
    assert!(!ui.shows(ADVICE));
    for is_there in [false, true] {
        let app = std::mem::replace(&mut ui.app, Ui::fresh().app);
        ui.app = app.in_zellij(is_there);
        assert_eq!(ui.shows(ADVICE), is_there, "{}", ui.text());
    }

    // Something newer is more important.
    ui.ctrl('c');
    assert!(ui.bottom().contains(":q"), "{}", ui.text());
    assert!(!ui.shows(ADVICE), "{}", ui.text());
    ui.keys("a");
    assert!(ui.shows(ADVICE), "{}", ui.text());

    // The sprints lie over the form, and take the key for nothing.
    ui.click("Sprint  ");
    assert!(ui.shows("Esc Cancel"), "{}", ui.text());
    assert!(!ui.shows(ADVICE), "{}", ui.text());
    ui.key(ESC);
    assert!(ui.shows(ADVICE), "{}", ui.text());

    // No form, or one where nothing is to be sent.
    ui.key(ESC);
    assert!(!ui.shows(ADVICE), "{}", ui.text());
    ui.right_click("PAY-142");
    assert!(!ui.shows(ADVICE), "{}", ui.text());
}
