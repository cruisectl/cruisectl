//! No notifications for now.

use cruisectl::domain::Snapshot;
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::support::*;

fn with_mute(is_muted: bool) -> Snapshot {
    Snapshot {
        is_muted,
        ..snapshot()
    }
}

fn mutes(is_muted: bool) -> [Effect; 1] {
    [Effect::Send(ToEngine::Mute(is_muted))]
}

#[test]
fn a_key_mutes_and_ends_it_again() {
    let mut ui = Ui::showing(with_mute(false));
    assert!(!ui.lines()[0].contains("muted"));

    assert_eq!(ui.keys("Q"), mutes(true));
    let expected = "Notifications are muted until you press Q again.";
    assert!(ui.bottom().contains(expected), "{}", ui.bottom());

    ui.app.on_message(ToUi::Snapshot(Box::new(with_mute(true))));
    let top = ui.lines()[0].clone();
    assert!(top.contains("muted   "), "{top}");
    assert_eq!(ui.keys("Q"), mutes(false));
    let expected = "Notifications aren't muted any more.";
    assert!(ui.bottom().contains(expected), "{}", ui.bottom());
}

#[test]
fn a_command_does_the_same() {
    let mut ui = Ui::showing(with_mute(false));
    assert_eq!(ui.command(":mute"), mutes(true));
    ui.app.on_message(ToUi::Snapshot(Box::new(with_mute(true))));
    assert_eq!(ui.command(":mute"), mutes(false));
}

#[test]
fn a_click_on_the_word_at_the_top_ends_it() {
    let mut ui = Ui::showing(with_mute(true));
    assert_eq!(ui.click("muted"), mutes(false));
}

#[test]
fn without_an_engine_nothing_is_said_to_be_muted() {
    let mut ui = Ui::showing(with_mute(false));
    ui.app.on_disconnect();
    assert_eq!(ui.keys("Q"), []);
    let bottom = ui.bottom();
    assert!(bottom.contains("The engine isn't running."), "{bottom}");

    // What stands behind that would come now.
    ui.keys("j");
    let bottom = ui.bottom();
    assert!(!bottom.contains("muted"), "{bottom}");
}
