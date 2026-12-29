//! Models of Ollama that suit this computer as agents.

use cruisectl::domain::local_models::{ModelList, ModelPlace, SuitedModels};
use cruisectl::domain::{Content, Subject};
use cruisectl::protocol::ToUi;
use cruisectl::ui::app::Effect;
use jiff::SignedDuration;

use super::lists::*;
use super::support::*;

const FIRST: &str = "gpt-oss:20b";
const SECOND: &str = "qwen3.5:9b";

/// The engine has answered with the models of the demo, as `change` says.
fn changed(change: impl Fn(&mut SuitedModels)) -> Ui {
    let mut ui = open(":models", real_snapshot());
    ui.read_changed(|content| {
        if let Content::LocalModels(page) = content {
            change(&mut page.found);
        }
    });
    ui
}

fn all() -> Ui {
    changed(|_| {})
}

/// The engine has no list, and says why.
fn without(why: &str) -> Ui {
    let mut ui = open(":models", real_snapshot());
    let (ask, at) = ui.looks_for(now()).expect("a question");
    let answer = Err(why.to_string());
    ui.app.on_message(ToUi::Look { ask, at, answer });
    ui
}

#[track_caller]
fn assert_shows_not(ui: &Ui, text: &str) {
    assert!(!ui.shows(text), "{text:?} in\n{}", ui.text());
}

#[test]
fn the_list_shows_what_each_model_costs_and_how_to_get_one() {
    let ui = all();

    assert_shows(
        &ui,
        &[
            "llmfit sees",
            FIRST,
            "13.8 GB",
            "graphics card and memory",
            SECOND,
            "can be much lower",
            "cruisectl models",
        ],
    );
    assert!(cursor_row(&ui).contains(FIRST), "{}", ui.text());
    insta::assert_snapshot!("models_80x24", ui.text());
}

#[test]
fn what_is_bad_about_the_model_at_the_cursor_is_explained() {
    let mut ui = all();
    assert_shows_not(&ui, "Small: ");

    ui.keys("j");

    assert!(cursor_row(&ui).contains(SECOND), "{}", ui.text());
    assert_shows(
        &ui,
        &["Small: agents with these models often need your help"],
    );
}

#[test]
fn without_a_list_the_reason_and_the_way_on_are_there() {
    let mut ui = without("llmfit isn't installed. How to install it: https://example.com");
    assert_shows(&ui, &["llmfit isn't installed.", "https://example.com"]);
    assert_shows_not(&ui, "None of the models");
    let later = now() + SignedDuration::from_hours(1);
    assert_eq!(ui.looks_for(later), None);

    ui.keys("R");

    assert_shows(&ui, &["Looking at this computer again."]);
    let again = ui.looks_for(later).map(|(_, at)| at);
    assert_eq!(again, Some(Subject::LocalModels));
}

#[test]
fn the_computer_is_looked_at_again_only_on_wish() {
    let mut ui = all();
    let later = now() + SignedDuration::from_hours(1);
    assert_eq!(ui.looks_for(later), None);

    ui.keys("R");

    assert_shows(&ui, &["Looking at this computer again.", FIRST]);
    let again = ui.looks_for(later).map(|(_, at)| at);
    assert_eq!(again, Some(Subject::LocalModels));
}

#[test]
fn the_line_for_the_settings_can_be_copied() {
    let mut ui = all();
    ui.keys("j");

    let effects = ui.keys("y");

    let line = format!("agents = [\"opencode: ollama/{SECOND}\"]");
    assert_eq!(effects, [Effect::Copy(line)]);
    assert_shows(&ui, &["Copied."]);
}

#[test]
fn what_may_be_missing_in_the_list_is_told() {
    let ui = changed(|models| {
        models.list = ModelList::NotLoaded;
        models.unknown = vec!["new:1b".into()];
    });

    assert_shows(
        &ui,
        &["New models can be missing.", "can't judge new:1b", FIRST],
    );
}

#[test]
fn if_no_model_suits_the_list_says_so_and_how_to_go_on() {
    let ui = changed(|models| models.models.clear());

    assert_shows(
        &ui,
        &["llmfit sees", "None of the models", "name any model"],
    );
    assert_shows_not(&ui, "cruisectl models");
}

/// A click and the filter work as in every list.
#[test]
fn a_model_is_found_with_the_mouse_and_with_the_filter() {
    let mut ui = all();
    ui.click(SECOND);
    assert!(cursor_row(&ui).contains(SECOND), "{}", ui.text());

    ui.keys("/gpt");
    ui.key(ENTER);

    assert!(cursor_row(&ui).contains(FIRST), "{}", ui.text());
    assert_shows_not(&ui, SECOND);
}

#[test]
fn a_long_text_leaves_room_for_the_list_and_says_that_it_is_cut() {
    let ui = changed(|models| {
        let first = models.models[0].clone();
        let many = (0..30).map(|number| {
            let mut model = first.clone();
            model.name = format!("model-{number}:20b");
            model.place = ModelPlace::Memory;
            model
        });
        models.models = many.collect();
        models.unknown = (0..90).map(|number| format!("new-{number}:20b")).collect();
    });
    assert_shows(
        &ui,
        &[
            "model-0:20b",
            "model-3:20b",
            "The window is too small",
            "run in a terminal: cruisectl models",
        ],
    );
}
