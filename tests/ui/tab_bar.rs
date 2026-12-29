//! The row of names at the top: `Tab`, `gt` and `gT` go along the one that is on show, the
//! screens above a list and the tabs above a story.

use crossterm::event::KeyCode;
use cruisectl::domain::Snapshot;

use super::detail_support::{detail, open_tab, story, title_of_page, two_prs};
use super::lists::{go_to, open};
use super::split_support::{LARGE, Split};
use super::support::*;

/// With works of agents, the queue is there too.
const SCREENS: [&str; 7] = [
    "[My work",
    "[Board",
    "[Backlog",
    "[Pipelines",
    "[Agents",
    "[Queue",
    "[Log",
];

fn ui_with(data: Snapshot) -> Ui {
    let mut ui = Ui::showing(data);
    ui.size = (120, 30);
    ui
}

fn ui() -> Ui {
    ui_with(with_works(snapshot()))
}

fn is_on(ui: &Ui, screen: &str) -> bool {
    ui.lines()[0].contains(screen)
}

/// The story that has every tab, on the first one.
fn open_story() -> Ui {
    let mut ui = open(":backlog", snapshot());
    ui.size = (120, 30);
    go_to(&mut ui, "PAY-142");
    ui.key(ENTER);
    // The move behind it ends the number.
    ui.keys("1gg");
    assert_eq!(open_tab(&ui), "1 Overview");
    ui
}

#[test]
fn tab_goes_along_the_screens_and_round() {
    let mut ui = ui();
    for screen in SCREENS.into_iter().cycle().skip(1).take(7) {
        ui.key(TAB);
        assert!(is_on(&ui, screen), "{screen}:\n{}", ui.text());
    }
    for screen in SCREENS.into_iter().rev() {
        ui.key(KeyCode::BackTab);
        assert!(is_on(&ui, screen), "{screen}:\n{}", ui.text());
    }
}

#[test]
fn gt_and_its_capital_do_the_same_as_tab() {
    let mut ui = ui();
    ui.keys("gt");
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    ui.keys("gTgT");
    assert!(is_on(&ui, "[Log"), "{}", ui.text());

    let mut ui = open_story();
    ui.keys("gt");
    assert_eq!(open_tab(&ui), "2 Story");
    ui.keys("gTgT");
    assert_eq!(open_tab(&ui), "6 Checks");
}

#[test]
fn a_number_before_gt_names_the_screen() {
    for from in [":work", ":log", ":agents"] {
        let mut ui = ui();
        ui.command(from);
        ui.keys("3gt");
        assert!(is_on(&ui, "[Backlog"), "{from}:\n{}", ui.text());
    }
    let mut ui = ui();
    ui.keys("6gt");
    assert!(is_on(&ui, "[Queue"), "{}", ui.text());
    ui.keys("2gT");
    assert!(is_on(&ui, "[Pipelines"), "{}", ui.text());
}

#[test]
fn a_number_without_a_screen_says_how_many_there_are() {
    let mut ui = ui();
    for keys in ["8gt", "300gt"] {
        ui.keys(keys);
        assert!(is_on(&ui, "[My work"), "{}", ui.text());
        assert_eq!(ui.bottom(), " There are 7 screens at the top.", "{keys}");
    }
    ui.keys("1gt");
    assert_eq!(ui.bottom(), " This screen is open already.");
}

/// A screen that isn't at the top can't be the next one.
#[test]
fn only_the_screens_at_the_top_count() {
    let mut ui = ui_with(snapshot());
    ui.command(":agents");
    ui.key(TAB);
    assert!(is_on(&ui, "[Log"), "{}", ui.text());
    ui.key(TAB);
    assert!(is_on(&ui, "[My work"), "{}", ui.text());

    // An open one is there, behind the log.
    for command in [":report", ":demo", ":noticed", ":saved", ":repos"] {
        ui.command(command);
        ui.key(KeyCode::BackTab);
        assert!(is_on(&ui, "[Log"), "{command}:\n{}", ui.text());
        ui.command(command);
        ui.key(TAB);
        assert!(is_on(&ui, "[My work"), "{command}:\n{}", ui.text());
    }
}

#[test]
fn esc_leads_back_to_the_screen_before_tab() {
    let mut ui = ui();
    ui.key(TAB);
    ui.key(TAB);
    ui.key(ESC);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
}

/// Its names are on show there.
#[test]
fn tab_leads_from_the_help_to_the_screen_beside() {
    let mut ui = ui();
    ui.keys("?");
    ui.key(TAB);
    assert!(is_on(&ui, "[Board"), "{}", ui.text());
    assert!(ui.shows("In Progress"), "{}", ui.text());
}

#[test]
fn a_program_gets_tab_only_while_somebody_types_there() {
    let mut split = Split::columns(LARGE, &["alpha", "bravo"]);
    split.keys("i");
    split.key(TAB);
    assert!(is_on(&split.ui, "[Agents"), "{}", split.ui.text());
    assert_eq!(split.typed()["bravo"], "<Tab>");

    split.ctrl('q');
    split.key(TAB);
    assert!(is_on(&split.ui, "[Log"), "{}", split.ui.text());
}

/// Beside the agents, the names of the screens stay at the top, but the story has the keys.
#[test]
fn tab_is_for_the_story_in_a_pane() {
    let mut ui = ui();
    ui.command(":agents");
    ui.keys("gs");
    let before = open_tab(&ui);
    ui.key(TAB);
    assert!(is_on(&ui, "[Agents"), "{}", ui.text());
    assert_ne!(open_tab(&ui), before);
}

#[test]
fn h_and_l_go_to_the_tab_beside_and_stop_at_the_ends() {
    let mut ui = open_story();
    for key in ["l", "h"] {
        let names = ["2 Story", "3 Agent", "4 Changes", "5 Review", "6 Checks"];
        let back = ["5 Review", "4 Changes", "3 Agent", "2 Story", "1 Overview"];
        for name in if key == "l" { names } else { back } {
            ui.keys(key);
            assert_eq!(open_tab(&ui), name, "{key}");
        }
        let end = open_tab(&ui);
        ui.keys(key);
        assert_eq!(open_tab(&ui), end, "{key}");
        let text = if key == "l" { "last" } else { "first" };
        assert_eq!(ui.bottom(), format!(" This is the {text} tab."));
    }
    ui.key(KeyCode::Right);
    assert_eq!(open_tab(&ui), "2 Story");
    ui.key(KeyCode::Left);
    assert_eq!(open_tab(&ui), "1 Overview");
}

/// They go from one to the other where the page is about one of them.
#[test]
fn h_and_l_stay_with_several_pull_requests() {
    let mut ui = detail(two_prs(), story(142));
    ui.keys("4");
    ui.keys("l");
    assert!(ui.shows("#77") && ui.shows("2 of 2"), "{}", ui.text());
    ui.keys("l");
    assert_eq!(open_tab(&ui), "4 Changes");
    let last = " This is the last pull request. Tab goes to the next tab.";
    assert_eq!(ui.bottom(), last);
    ui.keys("hh");
    let first = " This is the first pull request. Shift+Tab goes to the tab before.";
    assert_eq!(ui.bottom(), first);

    ui.keys("2");
    ui.keys("h");
    assert_eq!(open_tab(&ui), "1 Overview");
}

/// The digit alone opens the tab already, so a quick `gt` behind it must not go on.
#[test]
fn a_number_before_gt_names_the_tab_of_a_story() {
    let mut ui = open_story();
    ui.keys("4gt");
    assert_eq!(open_tab(&ui), "4 Changes");
    ui.keys("gt");
    assert_eq!(open_tab(&ui), "5 Review");

    // Tab is no part of it.
    ui.keys("2");
    ui.key(TAB);
    assert_eq!(open_tab(&ui), "3 Agent");
    // Nor is what comes later.
    ui.keys("2");
    for key in ['g', 't'] {
        ui.key_after(3000, KeyCode::Char(key));
    }
    assert_eq!(open_tab(&ui), "3 Agent");
}

/// The `g` says already that the digit belongs to it.
#[test]
fn a_slow_t_still_names_the_tab_of_a_story() {
    let mut ui = open_story();
    for (after, key) in [(0, '3'), (500, 'g'), (1300, 't')] {
        ui.key_after(after, KeyCode::Char(key));
    }
    assert_eq!(open_tab(&ui), "3 Agent");
}

#[test]
fn a_page_with_one_tab_says_so() {
    let mut ui = open(":pipelines", snapshot());
    go_to(&mut ui, "Nightly");
    ui.key(ENTER);
    let page = title_of_page(&ui);
    for key in ["h", "l", "gt", "gT"] {
        ui.keys(key);
        assert_eq!(ui.bottom(), " There is no other tab here.", "{key}");
        assert_eq!(title_of_page(&ui), page);
    }
}

#[test]
fn after_g_the_last_line_names_the_tabs() {
    let mut ui = ui();
    ui.keys("g");
    assert!(ui.hints().contains("tT Tabs"), "{}", ui.hints());
    ui.key(ESC);
    // The way to each screen counts more in a small window.
    ui.size = (80, 24);
    ui.keys("g");
    assert!(ui.hints().contains("o Log"), "{}", ui.hints());
}
