//! What all forms have in common: where the keys go, and a last row that sends it. Some
//! terminals keep `Ctrl+s` for themselves.

use crossterm::event::{KeyCode, MouseEventKind};
use cruisectl::domain::*;
use cruisectl::protocol::{DraftRequest, ToEngine};
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::posts_care::time_page;
use super::pull_requests;
use super::reviewing;
use super::reviewing_team;
use super::signs::{in_colors, look_of, on_white};
use super::support::*;
use super::{new_story_support, posts_support, starting};

pub const SEND_ROW: &str = "Ctrl+s or F2";

/// The form for a merge, which has a choice, a short text and a long one.
pub fn merging(change: impl Fn(&mut MergePlan)) -> Ui {
    let mut ui = detail(snapshot(), pr(83));
    assert_eq!(ui.command(":merge"), []);
    ui.read_changed(|content| {
        if let Content::MergePlan(plan) = content {
            plan.merge = MergeState::Ready;
            plan.clean = Cleanliness::Clean(plan.head.clone());
            change(plan);
        }
    });
    ui
}

/// The rows of the form without the line above it and the one below.
pub fn row_with(ui: &Ui, text: &str) -> String {
    let rows = ui.lines().into_iter().skip(2);
    let mut rows = rows.filter(|row| row.contains(text));
    let row = rows.next();
    row.unwrap_or_else(|| panic!("no {text}\n{}", ui.text()))
        .trim_end()
        .to_owned()
}

/// The rows with the sign of the cursor.
pub fn chosen(ui: &Ui) -> Vec<String> {
    let rows = ui.lines().into_iter().skip(2);
    let rows = rows.filter(|row| row.contains('❯'));
    rows.map(|row| row.trim_end().to_owned()).collect()
}

pub fn is_deed(effects: &[Effect]) -> bool {
    matches!(effects, [Effect::Send(ToEngine::Do { .. })])
}

#[test]
fn names_and_values_stand_in_columns_and_one_sign_says_where_the_keys_go() {
    let mut ui = merging(|_| {});

    assert_eq!(
        chosen(&ui),
        [" ❯ How     [One commit]    Merge commit     Rebase"]
    );
    let title = row_with(&ui, "Add audit log endpoint (#83)");
    assert_eq!(title, "   Title   Add audit log endpoint (#83)");

    ui.key(KeyCode::Tab);
    assert_eq!(chosen(&ui), [" ❯ Title   Add audit log endpoint (#83)"]);

    // Also in a text of several rows, beside the one with the cursor.
    ui.key(KeyCode::Tab);
    ui.keys("First");
    ui.key(ENTER);
    ui.keys("Two");
    assert_eq!(chosen(&ui), [" ❯ Two"]);
    assert_eq!(row_with(&ui, "First"), "   First");
}

/// Otherwise the user has to learn anew in each form where the keys go.
#[test]
fn the_name_of_the_chosen_field_looks_the_same_in_every_form() {
    let forms = vec![
        (merging(|_| {}), "How"),
        (new_story_support::form(), "Title*"),
        (posts_support::form_with(time_page()), "Time spent"),
        (
            posts_support::form_with(time_page()),
            "Comment, if you like",
        ),
        (starting::form(), "Repo"),
        (starting::form(), "You tell the agent"),
    ];
    let (here, dim) = (on_white().here(), on_white().dim());
    for (ui, name) in forms {
        let mut ui = in_colors(ui);
        let is_chosen = |ui: &Ui| look_of(ui, name) == (here.fg, here.add_modifier);
        for _ in 0..8 {
            if !is_chosen(&ui) {
                ui.key(KeyCode::Tab);
            }
        }
        assert!(is_chosen(&ui), "{name}\n{}", ui.text());

        ui.key(KeyCode::Tab);

        let other = look_of(&ui, name);
        assert_eq!(other, (dim.fg, dim.add_modifier), "{name}\n{}", ui.text());
    }
}

#[test]
fn an_empty_field_says_so_until_the_keys_go_there() {
    let mut ui = merging(|_| {});
    ui.key(KeyCode::Tab);
    ui.ctrl('u');
    assert_eq!(chosen(&ui), [" ❯ Title"]);

    ui.key(KeyCode::Tab);
    assert_eq!(row_with(&ui, "Title"), "   Title   empty");
}

#[test]
fn the_last_row_sends_the_form() {
    let mut ui = merging(|_| {});
    let row = "Merge   Ctrl+s or F2";
    assert_eq!(row_with(&ui, SEND_ROW), format!("   {row}"));

    for _ in 0..3 {
        ui.key(KeyCode::Tab);
    }
    assert_eq!(chosen(&ui), [format!(" ❯ {row}")]);
    assert!(ui.shows(" Enter Merge "), "{}", ui.text());
    assert!(is_deed(&ui.key(ENTER)), "{}", ui.text());
}

#[test]
fn a_click_on_the_last_row_sends_the_form() {
    let mut ui = merging(|_| {});
    let effects = ui.click("Merge   Ctrl+s");
    assert!(is_deed(&effects), "{}", ui.text());
}

#[test]
fn the_keys_go_round_the_fields_and_the_last_row() {
    let mut ui = merging(|_| {});
    ui.key(KeyCode::BackTab);
    assert!(chosen(&ui)[0].contains(SEND_ROW), "{}", ui.text());

    ui.key(KeyCode::Up);
    ui.keys("x");
    assert_eq!(chosen(&ui), [" ❯ x"]);

    ui.key(KeyCode::Tab);
    ui.key(KeyCode::Tab);
    assert!(chosen(&ui)[0].contains(" How "), "{}", ui.text());
}

/// Whoever types on doesn't look where the keys go.
#[test]
fn only_enter_counts_on_the_last_row() {
    let mut ui = merging(|_| {});
    ui.key(KeyCode::BackTab);
    let before = ui.text();
    assert_eq!(ui.keys("a b"), []);
    assert_eq!(ui.key(KeyCode::Down), []);
    assert_eq!(ui.key(KeyCode::Right), []);
    assert_eq!(ui.app.on_paste("pasted"), []);
    assert_eq!(ui.text(), before);
}

#[test]
fn without_a_field_the_last_row_gets_the_keys_only_when_asked_for() {
    let mut ui = merging(|plan| plan.has_queue = true);
    assert!(chosen(&ui).is_empty(), "{}", ui.text());
    assert!(
        ui.shows("Ctrl+s Into the queue   Tab Next"),
        "{}",
        ui.text()
    );
    assert_eq!(ui.key(ENTER), []);

    ui.key(KeyCode::Tab);
    assert_eq!(chosen(&ui), [format!(" ❯ Into the queue   {SEND_ROW}")]);
    assert!(is_deed(&ui.key(ENTER)), "{}", ui.text());
}

#[test]
fn a_form_that_can_not_be_sent_has_no_such_row() {
    let ui = merging(|plan| plan.is_stacked = true);
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());

    let mut ui = detail(snapshot(), pr(83));
    assert_eq!(ui.command(":merge"), []);
    assert!(!ui.shows(SEND_ROW), "{}", ui.text());
}

#[test]
fn a_text_alone_has_the_row_too() {
    let mut ui = reviewing::changes(snapshot());
    reviewing::form(&mut ui, "c", None);
    ui.keys("Fine");
    ui.key(KeyCode::Tab);
    assert_eq!(chosen(&ui), [format!(" ❯ Save   {SEND_ROW}")]);
    let (_, request) = reviewing::asks(&ui.key(ENTER));
    assert!(matches!(request, DraftRequest::Note { .. }), "{request:?}");
}

/// Whoever reads on with it doesn't look where the keys go, and the next `Enter` would send it.
#[test]
fn the_wheel_never_moves_the_keys_to_another_row() {
    // With a rebase there is no text that would hold them up.
    let rebased = || {
        let mut ui = merging(|_| {});
        ui.click("Rebase");
        ui
    };
    let on_code = |key| {
        let mut ui = reviewing::changes(snapshot());
        reviewing::form(&mut ui, key, None);
        ui
    };
    let all: [&dyn Fn() -> Ui; 6] = [
        &|| merging(|_| {}),
        &rebased,
        &|| reviewing_team::form(85),
        // A note, and a review.
        &|| on_code("c"),
        &|| on_code("a"),
        // One row, so that the cursor in it has nowhere to go either.
        &|| pull_requests::texts(|plan| plan.body = "Why".into()),
    ];
    for open in all {
        let mut ui = open();
        for _ in 0..5 {
            let row = chosen(&ui);
            for way in [MouseEventKind::ScrollDown, MouseEventKind::ScrollUp] {
                assert_eq!(ui.mouse(way, (20, 8)), []);
                assert_eq!(chosen(&ui), row, "{way:?}\n{}", ui.text());
            }
            ui.key(KeyCode::Tab);
        }
    }
}

#[test]
fn the_wheel_scrolls_a_long_text() {
    let mut ui = merging(|_| {});
    ui.key(KeyCode::Tab);
    ui.key(KeyCode::Tab);
    ui.app.on_paste(&"One more\n".repeat(40));
    ui.keys("The end");
    ui.mouse(MouseEventKind::ScrollUp, (20, 12));
    assert_eq!(chosen(&ui), [" ❯ One more"]);
    ui.mouse(MouseEventKind::ScrollDown, (20, 12));
    assert_eq!(chosen(&ui), [" ❯ The end"]);

    // Also while the keys are elsewhere.
    ui.key(KeyCode::Tab);
    for _ in 0..12 {
        ui.mouse(MouseEventKind::ScrollUp, (20, 12));
    }
    assert!(!ui.shows("The end"), "{}", ui.text());
    assert!(chosen(&ui)[0].contains(SEND_ROW), "{}", ui.text());
}

/// Nobody can change what is on its way, so it shouldn't look as if.
#[test]
fn the_wheel_waits_while_a_form_is_on_its_way() {
    let mut ui = merging(|_| {});
    ui.key(KeyCode::Tab);
    ui.key(KeyCode::Tab);
    ui.app.on_paste(&"One more\n".repeat(40));
    assert!(is_deed(&ui.ctrl('s')), "{}", ui.text());
    let before = ui.text();
    for _ in 0..12 {
        ui.mouse(MouseEventKind::ScrollUp, (20, 12));
    }
    assert_eq!(ui.text(), before);
}
