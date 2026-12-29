//! The first rows of an open story or pull request: the way back, its name, how it is, and
//! its tabs. The names of the screens give way to them.

use cruisectl::domain::{Snapshot, StoryKey};
use cruisectl::protocol::ToEngine;
use cruisectl::ui::app::Effect;

use super::detail_support::*;
use super::split_support::*;
use super::support::*;
use super::way_back::{follow, read};

fn top(ui: &Ui) -> String {
    ui.lines()[0].trim_end().to_string()
}

fn opened(s: Snapshot, number: u32) -> Ui {
    let mut ui = Ui::showing(s);
    ui.keys(&format!("/PAY-{number}"));
    ui.key(ENTER);
    ui.key(ENTER);
    ui
}

/// All that needs the user is gone, apart from what this story asks for.
fn only(number: u32) -> Snapshot {
    with(|s| {
        let key = StoryKey(format!("PAY-{number}"));
        s.stories.retain(|story| story.key == key);
        s.prs.retain(|pr| pr.story.as_ref() == Some(&key));
        s.sessions.retain(|session| session.story == key);
        s.runs.clear();
        s.works = Some(Vec::new());
    })
}

#[test]
fn two_rows_say_where_the_user_is_and_how_the_story_is() {
    let ui = opened(snapshot(), 142);

    let rows = ui.lines();
    assert!(
        rows[0].starts_with(" My work / PAY-142  Retry failed webhooks  "),
        "{}",
        rows[0]
    );
    assert!(
        rows[0].ends_with("In Progress   DEMO   5 more need you"),
        "{}",
        rows[0]
    );
    assert_eq!(
        rows[1].trim_end(),
        "[1 Overview]  2 Story   3 Agent   4 Changes   5 Review   6 Checks"
    );
    assert_eq!(rows[2], "─".repeat(80));
    assert_eq!(rows[3].trim_end(), "❯Needs you");
}

#[test]
fn the_brackets_go_with_the_open_tab() {
    let mut ui = opened(snapshot(), 142);

    ui.keys("6");
    assert!(ui.lines()[1].contains(" 5 Review  [6 Checks]"));
    ui.click("2 Story");
    assert!(ui.lines()[1].starts_with(" 1 Overview  [2 Story]  3 Agent "));
}

#[test]
fn a_click_on_the_screen_leads_back_to_it() {
    let mut ui = opened(snapshot(), 142);

    ui.click("My work");

    assert!(top(&ui).starts_with("[My work 6] Board"), "{}", top(&ui));
}

#[test]
fn the_other_screens_come_back_with_the_list() {
    let mut ui = opened(snapshot(), 142);
    assert!(!top(&ui).contains("Pipelines"));

    ui.key(ESC);

    assert!(top(&ui).contains("Pipelines"));
}

#[test]
fn a_linked_story_names_the_one_before_it() {
    let mut ui = detail(snapshot(), story(142));
    read(&mut ui, 142, &[139]);
    follow(&mut ui, 139);
    assert!(top(&ui).starts_with(" PAY-142 / PAY-139  "), "{}", top(&ui));

    ui.click("PAY-142 /");

    assert!(top(&ui).starts_with(" My work / PAY-142  "), "{}", top(&ui));
}

/// `Esc` skips it too.
#[test]
fn a_linked_story_that_is_gone_is_no_way_back() {
    let mut ui = detail(snapshot(), story(142));
    read(&mut ui, 142, &[139]);
    follow(&mut ui, 139);

    show(
        &mut ui,
        with(|s| s.stories.retain(|story| story.key.0 != "PAY-142")),
    );

    assert!(top(&ui).starts_with(" My work / PAY-139  "), "{}", top(&ui));
}

#[test]
fn a_story_that_asks_for_nothing_counts_all_others() {
    let ui = opened(snapshot(), 151);
    assert!(top(&ui).ends_with("   6 need you"), "{}", top(&ui));
}

#[test]
fn if_nothing_else_needs_the_user_nothing_is_counted() {
    let ui = opened(only(142), 142);
    assert!(top(&ui).ends_with("In Progress   DEMO"), "{}", top(&ui));
}

#[test]
fn one_other_is_one() {
    let mut data = only(142);
    data.runs = snapshot().runs;
    data.runs.retain(|run| run.workflow == "Nightly e2e");
    let mut ui = opened(data, 142);
    ui.size = (100, 30);
    assert!(top(&ui).ends_with("   1 more needs you"), "{}", top(&ui));
}

#[test]
fn a_click_on_the_count_opens_the_next_one() {
    let mut ui = opened(snapshot(), 142);

    ui.click("5 more need you");

    assert!(
        ui.bottom().contains(" of 6 that need you: "),
        "{}",
        ui.bottom()
    );
}

#[test]
fn a_long_title_gives_way_and_the_count_before_the_state() {
    let long = with(|s| {
        for story in &mut s.stories {
            story.title = "Retry failed webhooks until each of them has arrived somewhere".into();
            story.status.name = "Waiting for the review".into();
        }
        s.mute = true.into();
    });
    let mut ui = opened(long, 142);

    let first = top(&ui);
    assert!(
        first.starts_with(" My work / PAY-142  Retry failed "),
        "{first}"
    );
    assert!(first.contains('…'), "{first}");
    assert!(
        first.ends_with("Waiting for the review   DEMO   muted"),
        "{first}"
    );

    ui.size = (160, 45);
    let first = top(&ui);
    assert!(
        first.contains("until each of them has arrived somewhere "),
        "{first}"
    );
    assert!(first.ends_with("   5 more need you"), "{first}");
}

#[test]
fn whoever_waits_for_a_notification_sees_that_they_are_muted() {
    let mut ui = opened(with(|s| s.mute = true.into()), 142);
    assert_eq!(ui.click("muted"), [Effect::Send(ToEngine::Mute(false))]);
}

#[test]
fn the_help_has_the_names_of_the_screens_above_it() {
    let mut ui = opened(snapshot(), 142);

    ui.keys("?");

    assert!(top(&ui).starts_with("[My work 6]"), "{}", top(&ui));
}

/// Its tabs can't be used then.
#[test]
fn a_form_over_a_story_leaves_only_the_title_above_it() {
    let mut ui = opened(snapshot(), 142);

    ui.keys("p");

    let rows = ui.lines();
    assert!(rows[0].starts_with(" My work / PAY-142 "), "{}", rows[0]);
    assert_eq!(rows[1], "─".repeat(80));
    assert!(
        rows[2].starts_with(" Send shop/billing-api#88 "),
        "{}",
        rows[2]
    );
    assert!(!ui.shows("1 Overview"), "{}", ui.text());
}

#[test]
fn beside_other_panes_the_names_of_the_screens_stay() {
    let mut split = Split::columns((120, 45), &["alpha"]);
    split.window("v");
    split.keys("/PAY-142");
    split.key(ENTER);
    split.keys("gs4");

    let rows = split.ui.lines();
    assert!(rows[0].contains("[Agents"), "{}", rows[0]);
    // The names of all tabs have no room there.
    let shows = |ui: &Ui, tabs: &str| ui.lines().iter().any(|row| row.starts_with(tabs));
    assert!(
        shows(&split.ui, " 1  2  3 [4 Changes] 5  6 "),
        "{}",
        split.ui.text()
    );
    split.ui.click("5  6 ");
    assert!(
        shows(&split.ui, " 1  2  3  4 [5 Review] 6 "),
        "{}",
        split.ui.text()
    );
}

/// The title says which story it is, so it comes before what else needs the user.
#[test]
fn the_count_never_cuts_the_title() {
    let titled = |title: &str| {
        let data = with(|s| {
            let story = s.stories.iter_mut().find(|story| story.key.0 == "PAY-142");
            story.expect("the story").title = title.into();
        });
        top(&opened(data, 142))
    };

    let fits = titled("Retry failed webhooks");
    assert!(
        fits.contains("Retry failed webhooks  In Progress"),
        "{fits}"
    );
    assert!(fits.ends_with("  5 more need you"), "{fits}");
    let longer = titled("Retry all failed webhooks");
    assert!(longer.contains("Retry all failed webhooks   "), "{longer}");
    assert!(longer.ends_with("In Progress   DEMO"), "{longer}");
}

/// The text moves up, so that the row the menu is about stays in view.
#[test]
fn a_menu_below_moves_the_text_but_not_the_tabs() {
    let mut ui = opened(snapshot(), 142);
    ui.keys(&"j".repeat(30));
    let head = ui.lines()[..3].to_vec();
    let row = cursor(&ui).replace('❯', " ");
    let before = ui.place_of(row.trim()).1;
    ui.right_click(row.trim());

    assert!(ui.shows("Up Down Move"), "{}", ui.text());
    assert!(ui.place_of(row.trim()).1 < before, "{}", ui.text());
    assert_eq!(ui.lines()[..3], head, "{}", ui.text());
}
