//! No notifications for now.

use cruisectl::domain::Snapshot;
use cruisectl::protocol::{ToEngine, ToUi};
use cruisectl::ui::app::Effect;

use super::support::*;

fn with_mute(is_muted: bool) -> Snapshot {
    Snapshot {
        mute: is_muted.into(),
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
    assert!(top.contains("muted  "), "{top}");
    assert_eq!(ui.keys("Q"), mutes(false));
    let expected = "Notifications aren't muted any more.";
    assert!(ui.bottom().contains(expected), "{}", ui.bottom());
}

#[test]
fn in_a_small_window_the_word_at_the_top_takes_room_from_the_sprint_only() {
    let mut ui = Ui::showing(with_mute(true));
    ui.size = (160, 45);
    let top = ui.lines()[0].clone();
    assert!(
        top.ends_with("muted   DEMO   Sprint 42, 4 days left"),
        "{top}"
    );

    ui.size = (80, 24);
    let top = ui.lines()[0].clone();
    assert!(top.ends_with("  muted   DEMO   Sprint 42"), "{top}");
}

#[test]
fn a_command_does_the_same() {
    let mut ui = Ui::showing(with_mute(false));
    assert_eq!(ui.command(":mute"), mutes(true));
    ui.app.on_message(ToUi::Snapshot(Box::new(with_mute(true))));
    assert_eq!(ui.command(":mute"), mutes(false));
}

fn receive(ui: &mut Ui, is_muted: bool) {
    let next = Box::new(with_mute(is_muted));
    ui.app.on_message(ToUi::Snapshot(next));
}

#[test]
fn a_click_on_the_word_at_the_top_ends_it_also_behind_the_help() {
    let mut ui = Ui::showing(with_mute(true));
    ui.keys("?");
    assert_eq!(ui.click("muted"), mutes(false));
    assert!(!ui.bottom().contains("Close the help"), "{}", ui.bottom());

    let mut ui = Ui::showing(with_mute(true));
    assert_eq!(ui.click("muted"), mutes(false));
}

#[test]
fn a_click_on_the_message_can_only_end_it() {
    let mut ui = Ui::showing(with_mute(false));
    ui.keys("Q");
    // The engine hasn't answered yet, and then this snapshot is from before.
    receive(&mut ui, false);
    assert_eq!(ui.click("Notifications are muted"), mutes(false));

    // Another window may end it between the last look and the click.
    let mut ui = Ui::showing(with_mute(false));
    ui.keys("Q");
    receive(&mut ui, true);
    let place = ui.place_of("Notifications are muted");
    receive(&mut ui, false);
    assert_eq!(ui.blind_mouse(LEFT, place, 1000), mutes(false));
}

#[test]
fn the_message_goes_when_another_window_changes_it() {
    let mut ui = Ui::showing(with_mute(false));
    ui.keys("Q");
    receive(&mut ui, true);
    assert!(ui.shows("Notifications are muted until"));
    receive(&mut ui, false);
    assert!(!ui.shows("Notifications are muted until"), "{}", ui.text());

    receive(&mut ui, true);
    ui.keys("Q");
    receive(&mut ui, true);
    receive(&mut ui, false);
    assert!(ui.shows("aren't muted any more"));
    receive(&mut ui, true);
    assert!(!ui.shows("aren't muted any more"), "{}", ui.text());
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
