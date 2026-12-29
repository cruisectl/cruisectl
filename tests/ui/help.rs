//! The help: what it lists, and how it opens and closes.

use super::all_actions::everywhere;
use super::detail_support::{detail, story};
use super::lists::open;
use super::support::*;
use cruisectl::ui::command;
use cruisectl::ui::key::display;
use cruisectl::ui::keymap::KeyMap;

/// Scrolls through the help and collects every line.
fn whole_help(ui: &mut Ui) -> String {
    let mut seen = ui.text();
    for _ in 0..160 {
        ui.keys("j");
        seen.push_str(&ui.text());
    }
    seen
}

#[test]
fn help_lists_every_key_and_command_in_groups() {
    let mut ui = Ui::demo();
    ui.keys("?");
    let help = whole_help(&mut ui);

    for binding in KeyMap::default().bindings() {
        let action = binding.action;
        assert!(help.contains(action.group), "{}", action.group);
        let what = action.description;
        assert!(help.contains(what), "{what}");
        for keys in &binding.keys {
            assert!(help.contains(&display(keys)), "{}", display(keys));
        }
    }
    for name in command::complete("") {
        assert!(help.contains(&format!(":{name}")), "{name}");
    }
    assert!(help.contains(":q, :quit"));
    assert!(help.contains("Close, engine keeps running"), "{help}");
}

#[test]
fn the_help_names_commands_of_two_words() {
    let mut ui = Ui::demo();
    ui.keys("?");
    let help = whole_help(&mut ui);

    for (name, what) in [
        (":ready ask", "Ask a story's open questions"),
        (":ready yes", "Call a story ready"),
        (":ready no", "Don't call a story ready"),
        (":sprint create", "Create a sprint"),
        (":sprint start", "Start a sprint"),
        (":sprint close", "Complete a sprint"),
    ] {
        let is_there = |line: &str| {
            let rest = line.trim_start().strip_prefix(name);
            rest.is_some_and(|rest| rest.trim_start().starts_with(what))
        };
        assert!(help.lines().any(is_there), "{name}\n{help}");
    }
}

#[test]
fn help_scrolls_and_stops_at_both_ends() {
    let mut ui = Ui::demo();
    ui.keys("?");
    let top = ui.text();

    ui.keys("k");
    assert_eq!(ui.text(), top);
    ui.keys("G");
    let bottom = ui.text();
    assert_ne!(bottom, top);
    ui.keys("jjjj");
    assert_eq!(ui.text(), bottom);
    ui.keys("k");
    assert_ne!(ui.text(), bottom);
    ui.keys("gg");
    assert_eq!(ui.text(), top);
    ui.ctrl('d');
    assert_ne!(ui.text(), top);
    ui.ctrl('u');
    assert_eq!(ui.text(), top);
}

#[test]
fn the_position_in_the_help_covers_no_text() {
    let mut ui = Ui::demo();
    ui.keys("?");
    let row = |ui: &Ui| ui.lines().swap_remove(21).trim().to_string();
    assert!(row(&ui).starts_with("1-19 of "), "{}", row(&ui));

    ui.size.0 = 120;
    let position = row(&ui);
    let (_, total) = position.rsplit_once(" of ").expect("a position");
    let total: u16 = total.parse().expect("a number");
    // 20 of the 24 rows are for the help.
    ui.size.1 = total + 4;
    assert!(!ui.shows(&format!(" of {total}")), "{}", ui.text());
    ui.size.1 -= 1;
    let position = format!("1-{} of {total}", total - 2);
    assert!(ui.shows(&position), "{position}\n{}", ui.text());
}

#[test]
fn help_closes_and_the_screen_is_as_before() {
    let mut ui = Ui::probes();
    ui.keys("jj");
    let before = ui.text();

    ui.keys("?");
    assert!(ui.shows("Half a page down"));
    ui.keys("j");
    ui.key(ESC);
    assert_eq!(ui.text(), before);

    ui.keys("??");
    assert_eq!(ui.text(), before);
}

#[test]
fn a_command_that_opens_a_screen_leaves_the_help() {
    let mut ui = Ui::demo();
    ui.keys("?");
    ui.command(":board");

    assert!(ui.shows("In Review 3"));
}

#[test]
fn typing_help_never_closes_the_help() {
    let mut ui = Ui::demo();
    for _ in 0..2 {
        ui.command(":help");
        assert!(ui.shows("Half a page down"));
    }
    ui.keys("?");
    assert!(!ui.shows("Half a page down"));
}

#[test]
fn the_help_begins_with_moving_and_what_is_possible_here() {
    let mut ui = open(":board", snapshot());
    ui.size = (160, 90);
    ui.keys("?");
    let lines = ui.lines();
    let begins = |heading: &str| lines.iter().position(|line| line.starts_with(heading));
    let headings = [" Move ", " Possible here ", " General "];
    let places = headings.map(|heading| begins(heading).expect(heading));
    assert_eq!(places[0], 2, "{}", ui.text());
    assert!(places.is_sorted(), "{places:?}\n{}", ui.text());
}

/// The keys and texts below "Possible here", which is in the first column.
fn possible_here(ui: &mut Ui) -> Vec<(String, String)> {
    ui.size = (160, 100);
    ui.keys("?");
    let lines = ui.lines().into_iter();
    let below = lines.skip_while(|line| !line.starts_with(" Possible here"));
    let rows = below.skip(1).take_while(|line| {
        let is_row = line.starts_with(' ') && !line.starts_with("  ");
        is_row
    });
    let row = |line: String| {
        let mut parts = line.split("  ").map(str::trim).filter(|x| !x.is_empty());
        let mut next = || parts.next().expect("a part").to_string();
        (next(), next())
    };
    rows.map(row).collect()
}

/// The most useful first, and nothing that another group says.
#[test]
fn the_help_says_what_is_possible_on_each_page() {
    let mut all = String::new();
    everywhere(|name, make| {
        let is_example = [
            "the board",
            "the backlog",
            "a story",
            "a step of a story",
            "its changes",
            "a paused work",
            "two panes",
            "no engine",
            "a late engine",
        ];
        if !is_example.contains(&name) {
            return;
        }
        let rows = possible_here(&mut make());
        let rows = rows
            .iter()
            .map(|(keys, what)| format!("  {keys:8} {what}\n"));
        all.push_str(&format!("{name}\n{}\n", rows.collect::<String>()));
    });
    insta::assert_snapshot!("possible_here", all);
}

/// Neither silence nor a reason why it isn't possible after all.
#[test]
fn a_click_on_what_is_possible_here_says_how_to_do_it() {
    everywhere(|name, make| {
        for (keys, what) in possible_here(&mut make()) {
            let mut ui = make();
            possible_here(&mut ui);
            assert_eq!(ui.click(&what), [], "{name}: {what}");
            let said = ui.bottom();
            let is_told = said.contains("Close th") || said.contains("to undo the latest");
            assert!(is_told, "{name}: {keys} {what}: {said}");
        }
    });
}

#[test]
fn the_key_for_what_holds_a_story_up_says_that_the_help_is_open() {
    let mut ui = detail(real_snapshot(), story(142));
    ui.keys("?W");
    assert!(
        ui.bottom().contains("Close the help first, then press W."),
        "{}",
        ui.bottom()
    );
}

/// Nobody should have to read all commands to find them.
#[test]
fn the_keys_to_search_and_for_tabs_come_before_the_commands() {
    let mut ui = Ui::demo();
    ui.size = (80, 140);
    ui.keys("?");
    let lines = ui.lines();
    let find = |text: &str| {
        let found = lines.iter().position(|line| line.starts_with(text));
        found.unwrap_or_else(|| panic!("no {text} in\n{}", ui.text()))
    };
    let commands = find(" Commands");
    for (key, what) in [
        ("/", "Filter or search"),
        ("n", "Next match"),
        ("4", "Changes tab"),
    ] {
        let row = find(&format!(" {key} "));
        assert!(lines[row].contains(what), "{}", lines[row]);
        assert!(row < commands, "{what}");
    }
}

/// Without data there is nothing to do yet, so there is no heading without rows.
#[test]
fn the_help_has_no_empty_group() {
    let mut ui = Ui::fresh();
    ui.keys("?");
    assert!(!ui.shows("Possible here"), "{}", ui.text());
    assert!(ui.shows("Move down"), "{}", ui.text());
}

#[test]
fn the_help_has_the_key_for_a_column_beside_the_other_ones_for_cards() {
    let mut ui = Ui::demo();
    ui.size = (80, 140);
    ui.keys("?");
    let lines = ui.lines();
    let find = |text: &str| lines.iter().position(|line| line.contains(text));
    let sprint = find("Move to a sprint").expect("a row");
    assert_eq!(find("Move to a column"), Some(sprint - 1), "{}", ui.text());
    assert_eq!(find("Later"), None, "{}", ui.text());
}

/// Otherwise it is twice as long.
#[test]
fn the_help_has_two_columns_in_a_small_window() {
    for command in [
        ":work",
        ":board",
        ":backlog",
        ":pipelines",
        ":agents",
        ":log",
    ] {
        let mut ui = open(command, real_snapshot());
        ui.keys("?");
        let first = ui.lines().swap_remove(2);
        assert!(first.starts_with(" Move "), "{first}");
        assert_eq!(
            first.split_whitespace().count(),
            2,
            "{command}\n{}",
            ui.text()
        );
    }
}
