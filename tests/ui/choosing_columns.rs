//! Moving a card into any column of the board, without a mouse.

use std::collections::BTreeMap;

use crossterm::event::KeyCode;
use cruisectl::domain::{
    Action, BoardKind, Denied, ItemRef, Right, Snapshot, Status, StatusId, Story, UnsavedStage,
};
use cruisectl::ui::app::{App, Effect};
use cruisectl::ui::keymap::KeyMap;

use super::detail_support::{detail, list, pr, story};
use super::dragging::carry;
use super::kanban::kanban;
use super::lists::*;
use super::new_story_support::unsaved;
use super::split_support::UP;
use super::support::*;

const GONE: &str = "This has changed, so nothing was done.";

fn board_with(data: Snapshot) -> Ui {
    let mut ui = open(":board", data);
    ui.size = (160, 45);
    ui
}

fn board() -> Ui {
    board_with(snapshot())
}

/// The list of columns for the card.
fn choosing(ui: &mut Ui, card: &str) {
    ui.click(card);
    assert_eq!(ui.keys("m"), [], "it only asks where to");
    assert_shows(ui, &[&format!("Move {card} to"), "Esc Close"]);
}

fn move_to(id: u64, key: &str, to: &str) -> Effect {
    act(id, Action::move_story(story_key(key), status(to).id), false)
}

fn change(data: &mut Snapshot, name: &str, change: impl FnOnce(&mut Story)) {
    let mut stories = data.stories.iter_mut();
    change(stories.find(|story| story.key.0 == name).expect("a story"));
}

/// What stands behind the numbers.
fn entries(ui: &Ui) -> Vec<String> {
    let lines = ui.below();
    let entry = |number: usize| {
        let number = format!("   {number}  ");
        let text = lines.iter().find_map(|line| line.strip_prefix(&number))?;
        Some(text.trim().to_string())
    };
    (1..).map_while(entry).collect()
}

#[test]
fn a_card_goes_past_a_column() {
    let mut ui = board();
    choosing(&mut ui, "PAY-155");
    assert_eq!(entries(&ui), ["In Progress", "In Review", "Done"]);
    assert_eq!(ui.keys("3"), [move_to(1, "PAY-155", "Done")]);
    assert!(!ui.shows("Move PAY-155 to"), "{}", ui.text());

    // Also back again, and with the arrows.
    choosing(&mut ui, "PAY-133");
    assert_eq!(entries(&ui), ["To Do", "In Progress", "Done"]);
    ui.key(KeyCode::Down);
    ui.key(KeyCode::Up);
    assert_eq!(ui.key(ENTER), [move_to(2, "PAY-133", "To Do")]);
}

#[test]
fn it_sends_what_a_drop_on_the_column_sends() {
    for (card, onto, key) in [
        ("PAY-155", "In Review", "2"),
        ("PAY-155", "Done 1", "3"),
        ("PAY-133", "To Do", "1"),
    ] {
        let mut dragged = board();
        let to = carry(&mut dragged, card, onto);
        let mut chosen = board();
        choosing(&mut chosen, card);
        let sent = chosen.keys(key);
        assert_eq!(sent.len(), 1, "{card}");
        assert_eq!(sent, dragged.mouse(UP, to), "{card}");
    }
}

#[test]
fn it_works_in_a_small_window() {
    let mut ui = open(":board", snapshot());
    choosing(&mut ui, "PAY-155");
    assert_eq!(ui.keys("3"), [move_to(1, "PAY-155", "Done")]);
}

#[test]
fn esc_moves_nothing() {
    let mut ui = board();
    choosing(&mut ui, "PAY-155");
    assert_eq!(ui.key(ESC), []);
    assert!(!ui.shows("Move PAY-155 to"), "{}", ui.text());
}

/// The backlog has a key of its own.
#[test]
fn it_offers_the_columns_that_the_board_shows() {
    for kind in [
        BoardKind::Columns,
        BoardKind::ColumnsAndBacklog,
        BoardKind::BacklogColumn,
    ] {
        let mut ui = board_with(kanban(kind));
        choosing(&mut ui, "PAY-155");
        assert_eq!(
            entries(&ui),
            ["In Progress", "In Review", "Done"],
            "{kind:?}"
        );
    }
}

/// Its cards have a status that no column has, so nobody could get there.
#[test]
fn a_card_can_only_leave_the_column_without_a_status() {
    let mut data = snapshot();
    data.columns.retain(|column| column.name != "In Review");
    let mut ui = board_with(data);
    choosing(&mut ui, "PAY-155");
    assert_eq!(entries(&ui), ["In Progress", "Done"]);
    ui.key(ESC);
    choosing(&mut ui, "PAY-133");
    assert_eq!(entries(&ui), ["To Do", "In Progress", "Done"]);
}

#[test]
fn columns_with_the_same_name_can_be_told_apart() {
    // These only look the same.
    for name in ["In Progress", " In\u{a0}Progress\u{200b} "] {
        let mut data = snapshot();
        data.columns[2].name = name.into();
        let mut ui = board_with(data);
        choosing(&mut ui, "PAY-155");
        assert_eq!(
            entries(&ui),
            ["In Progress (column 2)", "In Progress (column 3)", "Done"]
        );
        assert_eq!(ui.keys("2"), [move_to(1, "PAY-155", "In Review")]);
    }
}

/// The list still has the old places behind the names.
#[test]
fn columns_with_the_same_name_that_changed_places_are_not_the_chosen_ones() {
    let mut data = snapshot();
    data.columns[2].name = "In Progress".into();
    let mut ui = board_with(data.clone());
    choosing(&mut ui, "PAY-155");
    data.columns.swap(1, 2);
    receive(&mut ui, data);
    assert_eq!(ui.keys("2"), []);
    assert_shows(&ui, &[GONE]);
}

#[test]
fn names_of_columns_are_only_text() {
    let mut data = snapshot();
    data.columns[3].name = "\u{1b}[31mEvil\u{7}".into();
    let mut ui = board_with(data);
    choosing(&mut ui, "PAY-155");
    assert!(!ui.text().contains(['\u{1b}', '\u{7}']), "{}", ui.text());
}

/// Whoever chooses from an old list may mean something else.
#[test]
fn a_choice_from_before_a_change_does_nothing() {
    let changes: [fn(&mut Snapshot); 5] = [
        |data| data.stories.retain(|story| story.key.0 != "PAY-155"),
        |data| drop(data.columns.remove(3)),
        |data| data.columns[3].name = "Shipped".into(),
        |data| data.columns[3].statuses = vec![StatusId("another".into())],
        // Somebody else has moved it meanwhile.
        |data| change(data, "PAY-155", |story| story.status = status("In Review")),
    ];
    for (index, change) in changes.into_iter().enumerate() {
        let mut ui = board();
        choosing(&mut ui, "PAY-155");
        let mut data = snapshot();
        change(&mut data);
        receive(&mut ui, data);
        assert_eq!(ui.keys("3"), [], "{index}");
        assert_shows(&ui, &[GONE]);
    }

    // What has nothing to do with it doesn't matter.
    let mut ui = board();
    choosing(&mut ui, "PAY-155");
    let mut data = snapshot();
    data.stories.retain(|story| story.key.0 != "PAY-133");
    receive(&mut ui, data);
    assert_eq!(ui.keys("3"), [move_to(1, "PAY-155", "Done")]);
}

#[test]
fn it_says_why_there_is_nothing_to_choose() {
    let denied = Snapshot {
        denied: vec![Denied {
            project: "PAY".into(),
            right: Right::Move,
        }],
        ..snapshot()
    };
    let mut alone = snapshot();
    alone.columns.truncate(1);
    alone.stories.retain(|story| story.status.name == "To Do");
    let mut closed = snapshot();
    closed.columns.truncate(2);
    closed.columns[1].statuses.clear();
    closed.stories.retain(|story| story.status.name == "To Do");
    let mut empty = snapshot();
    empty.stories.clear();
    for (data, why) in [
        (denied, "Your Jira account may not move stories of PAY."),
        (alone, "There is no other column."),
        (closed, "No card can go to another column."),
        (empty, "There is no card here."),
    ] {
        let mut ui = board_with(data);
        assert_eq!(ui.keys("m"), []);
        assert_shows(&ui, &[why]);
        assert!(!ui.shows("Esc Close"), "{}", ui.text());
    }
}

#[test]
fn a_story_that_is_not_in_jira_stays() {
    let mut ui = board_with(unsaved(&[(1, Some(42), UnsavedStage::Writing)]));
    ui.click("not saved");
    assert_eq!(ui.keys("m"), []);
    assert_shows(&ui, &["This story isn't in Jira yet."]);
}

#[test]
fn a_card_that_the_filter_hides_stays() {
    let mut ui = board();
    ui.keys("/nobody");
    ui.key(ENTER);
    assert_eq!(ui.keys("m"), []);
    assert_shows(&ui, &["There is no card here."]);
}

/// As after a move with the other keys: who moved a card wants to go on from there.
#[test]
fn the_cursor_stays_on_the_card_once_the_filter_is_cleared() {
    let moves: [fn(&mut Ui) -> Vec<Effect>; 2] = [
        |ui| ui.keys("L"),
        |ui| {
            ui.keys("m");
            ui.keys("1")
        },
    ];
    for move_it in moves {
        let mut ui = board();
        ui.click("PAY-155");
        ui.keys("/PAY-133");
        ui.key(ENTER);
        assert_eq!(move_it(&mut ui).len(), 1);
        ui.key(ESC);
        assert_shows(&ui, &["PAY-155"]);
        ui.key(ENTER);
        assert_shows(&ui, &["#83 Add audit log endpoint"]);
    }
}

#[test]
fn without_an_engine_it_does_not_ask_first() {
    let mut ui = board();
    ui.click("PAY-155");
    ui.app.on_disconnect();
    assert_eq!(ui.keys("m"), []);
    assert_shows(&ui, &["The engine isn't running."]);
    assert!(!ui.shows("Move PAY-155 to"), "{}", ui.text());
}

#[test]
fn without_an_engine_a_choice_moves_nothing() {
    let mut ui = board();
    choosing(&mut ui, "PAY-155");
    ui.app.on_disconnect();
    assert_eq!(ui.keys("3"), []);
    assert_shows(&ui, &["The engine stopped. Press r to restart it."]);
}

/// The board with these keys of the user.
fn board_with_keys(keys: &[(&str, &[&str])]) -> Ui {
    let own = |(name, keys): &(&str, &[&str])| {
        let keys = keys.iter().map(ToString::to_string).collect();
        (name.to_string(), keys)
    };
    let own: BTreeMap<String, Vec<String>> = keys.iter().map(own).collect();
    let keys = KeyMap::with(&own).expect("keys");
    let mut ui = Ui::with(App::new(keys));
    receive(&mut ui, snapshot());
    ui.command(":board");
    ui.size = (160, 45);
    ui.click("PAY-155");
    ui
}

#[test]
fn your_own_key_opens_it_and_is_shown() {
    let mut ui = board_with_keys(&[("status", &["X"])]);
    ui.right_click("PAY-155");
    assert_shows(&ui, &["Move to a column (X)"]);
    ui.key(ESC);
    assert_eq!(ui.keys("m"), []);
    assert!(!ui.shows("Move PAY-155 to"), "{}", ui.text());
    assert_eq!(ui.keys("X3"), [move_to(1, "PAY-155", "Done")]);
}

#[test]
fn its_key_can_be_for_something_else() {
    let keys: [(&str, &[&str]); 2] = [("status", &[]), ("card_right", &["m"])];
    let mut ui = board_with_keys(&keys);
    assert_eq!(ui.keys("m"), [move_to(1, "PAY-155", "In Progress")]);

    // It can still be chosen.
    let mut ui = board_with_keys(&keys);
    ui.right_click("PAY-155");
    assert!(!ui.shows("Move to a column ("), "{}", ui.text());
    assert_eq!(ui.click("Move to a column"), []);
    assert_eq!(ui.keys("3"), [move_to(1, "PAY-155", "Done")]);

    let mut ui = board_with_keys(&keys);
    ui.keys(" ");
    ui.keys("to a column");
    assert_eq!(ui.key(ENTER), []);
    assert_eq!(ui.keys("3"), [move_to(1, "PAY-155", "Done")]);
}

#[test]
fn it_works_with_the_mouse() {
    let mut ui = board();
    ui.right_click("PAY-155");
    ui.click("Move to a column (m)");
    assert_eq!(ui.click("3  Done"), [move_to(1, "PAY-155", "Done")]);

    // It isn't offered where it could do nothing.
    let mut data = snapshot();
    data.columns.truncate(1);
    data.stories.retain(|story| story.status.name == "To Do");
    let mut ui = board_with(data);
    ui.right_click("PAY-155");
    assert_shows(&ui, &["Menu ("]);
    assert!(!ui.shows("Move to a column"), "{}", ui.text());
}

#[test]
fn the_menu_has_it_also_as_a_change_of_the_status() {
    for typed in ["column", "status"] {
        let mut ui = board();
        ui.click("PAY-155");
        ui.keys(" ");
        ui.keys(typed);
        assert_shows(&ui, &["Move to a column"]);
        assert_eq!(ui.key(ENTER), []);
        assert_shows(&ui, &["Move PAY-155 to"]);
        assert_eq!(ui.keys("3"), [move_to(1, "PAY-155", "Done")], "{typed}");
    }
}

#[test]
fn the_menu_says_where_it_works() {
    for (screen, keys, why) in [
        (":queue", "", "open a story first"),
        (":backlog", "vjv", "only for one story at a time"),
    ] {
        let mut ui = open(screen, snapshot());
        ui.keys(keys);
        ui.keys(" ");
        ui.keys("to a column");
        let lines = ui.lines();
        let row = lines.iter().find(|line| line.contains("Move to a column"));
        let row = row.expect("a row");
        assert!(row.contains(why), "{row}");
    }
}

/// Whoever reads a story sees that it can move, without looking for it in the menu.
#[test]
fn the_last_line_names_it_where_a_story_is_read() {
    let mut on_page = detail(snapshot(), story(155));
    on_page.size = (100, 45);
    assert!(on_page.hints().contains("o Browser   m Move"));
    on_page.size = (160, 45);
    assert!(on_page.hints().contains("m Move   / Search"));
    let mut in_work = open(":work", snapshot());
    in_work.size = (160, 45);
    in_work.click("PAY-142");
    assert!(in_work.hints().contains("m Move"), "{}", in_work.hints());
    let mut in_backlog = open(":backlog", snapshot());
    in_backlog.size = (200, 45);
    assert!(in_backlog.hints().contains("m Move"));

    // It isn't named where it could do nothing.
    let mut data = snapshot();
    data.columns.truncate(1);
    data.stories.retain(|story| story.status.name == "To Do");
    let mut ui = detail(data, story(155));
    ui.size = (160, 45);
    assert!(!ui.hints().contains("m Move"), "{}", ui.hints());
}

/// The last line calls it "Move", which is too short for a list.
#[test]
fn a_right_click_lists_it_once() {
    let mut ui = open(":backlog", snapshot());
    ui.size = (160, 45);
    ui.right_click("PAY-161");
    let lines = ui.below();
    let named = lines.iter().filter(|line| line.contains("(m)")).count();
    assert_eq!(named, 1, "{}", ui.text());
    ui.click("Move to a column (m)");
    assert_eq!(ui.keys("1"), [move_to(1, "PAY-161", "In Progress")]);
}

/// A status that isn't the first one of its column.
#[test]
fn the_column_of_the_card_is_never_offered() {
    let mut data = snapshot();
    let blocked = Status {
        id: StatusId("blocked".into()),
        name: "Blocked".into(),
    };
    data.columns[1].statuses.push(blocked.id.clone());
    change(&mut data, "PAY-155", |story| story.status = blocked);
    let mut ui = board_with(data);
    choosing(&mut ui, "PAY-155");
    assert_eq!(entries(&ui), ["To Do", "In Review", "Done"]);
}

/// Nobody has to look for the card on the board first.
#[test]
fn a_story_moves_from_its_own_page() {
    for tab in ["1", "2", "3", "4", "5", "6"] {
        let mut ui = detail(snapshot(), story(155));
        ui.keys(tab);
        assert_eq!(ui.keys("m"), [], "it only asks where to");
        assert_shows(&ui, &["Move PAY-155 to"]);
        assert_eq!(entries(&ui), ["In Progress", "In Review", "Done"]);
        assert_eq!(ui.keys("3"), [move_to(1, "PAY-155", "Done")], "{tab}");
    }
}

#[test]
fn it_works_on_a_page_with_the_mouse_and_from_the_menu() {
    let mut ui = detail(snapshot(), story(155));
    ui.size = (160, 45);
    ui.keys(" ");
    ui.keys("to a column");
    assert_eq!(ui.key(ENTER), []);
    assert_eq!(ui.click("3  Done"), [move_to(1, "PAY-155", "Done")]);
}

/// Each of these belongs to a story, which the title of the list names.
#[test]
fn in_my_work_the_story_of_the_item_moves() {
    for (item, key) in [(story(155), "PAY-155"), (pr(88), "PAY-142")] {
        let mut ui = list(snapshot(), &[item]);
        assert_eq!(ui.keys("m"), []);
        assert_shows(&ui, &[&format!("Move {key} to")]);
        let sent = ui.click("Done");
        assert_eq!(sent, [move_to(1, key, "Done")]);
    }

    // Also with the mouse.
    let mut ui = open(":work", snapshot());
    ui.size = (160, 45);
    ui.right_click("PAY-142");
    ui.click("Move to a column (m)");
    assert_eq!(ui.click("Done"), [move_to(1, "PAY-142", "Done")]);
}

/// The board doesn't show it, but its page does.
#[test]
fn a_story_of_the_backlog_moves_from_its_page_too() {
    let mut ui = open(":backlog", snapshot());
    go_to(&mut ui, "PAY-161");
    ui.key(ENTER);
    ui.keys("m");
    assert_shows(&ui, &["Move PAY-161 to"]);
    assert_eq!(entries(&ui), ["In Progress", "In Review", "Done"]);
    assert_eq!(ui.keys("1"), [move_to(1, "PAY-161", "In Progress")]);
}

#[test]
fn a_story_moves_from_its_row_in_the_backlog() {
    let mut ui = open(":backlog", snapshot());
    go_to(&mut ui, "PAY-161");
    assert_eq!(ui.keys("m"), []);
    assert_shows(&ui, &["Move PAY-161 to"]);
    assert_eq!(entries(&ui), ["In Progress", "In Review", "Done"]);
    assert_eq!(ui.keys("1"), [move_to(1, "PAY-161", "In Progress")]);

    let mut ui = open(":backlog", unsaved(&[(1, None, UnsavedStage::Writing)]));
    ui.click("not saved");
    assert_eq!(ui.keys("m"), []);
    assert_shows(&ui, &["This story isn't in Jira yet."]);
}

/// As with `M`, a selected story is meant wherever the cursor is.
#[test]
fn of_the_selected_stories_only_one_can_go_to_a_column() {
    let mut ui = open(":backlog", snapshot());
    go_to(&mut ui, "PAY-160");
    ui.keys("vj");
    ui.keys("m");
    assert_shows(&ui, &["Move PAY-160 to"]);
    ui.key(ESC);
    ui.keys("v");
    assert_eq!(ui.keys("m"), []);
    assert_shows(&ui, &["Only one story at a time can go to a column."]);
    assert!(!ui.shows("Esc Close"), "{}", ui.text());
}

/// Its first column is the backlog, which is no column of the board.
#[test]
fn a_page_offers_the_same_columns_as_the_board() {
    for kind in [
        BoardKind::Columns,
        BoardKind::ColumnsAndBacklog,
        BoardKind::BacklogColumn,
    ] {
        for key in ["PAY-155", "PAY-133"] {
            let mut on_board = board_with(kanban(kind));
            choosing(&mut on_board, key);
            let item = ItemRef::Story(story_key(key));
            let mut on_page = detail(kanban(kind), item);
            on_page.keys("m");
            assert_eq!(entries(&on_page), entries(&on_board), "{kind:?} {key}");
        }
    }
}

#[test]
fn a_page_says_why_its_story_stays() {
    let denied = Snapshot {
        denied: vec![Denied {
            project: "PAY".into(),
            right: Right::Move,
        }],
        ..snapshot()
    };
    let mut alone = snapshot();
    alone.columns.truncate(1);
    alone.stories.retain(|story| story.status.name == "To Do");
    for (data, why) in [
        (denied, "Your Jira account may not move stories of PAY."),
        (alone, "There is no other column."),
    ] {
        let mut ui = detail(data, story(155));
        assert_eq!(ui.keys("m"), []);
        assert_shows(&ui, &[why]);
        assert!(!ui.shows("Move PAY-155 to"), "{}", ui.text());
    }
}

/// Somebody else has moved it meanwhile.
#[test]
fn an_old_choice_on_a_page_does_nothing() {
    let mut ui = detail(snapshot(), story(155));
    ui.keys("m");
    let mut data = snapshot();
    change(&mut data, "PAY-155", |story| {
        story.status = status("In Review");
    });
    receive(&mut ui, data);
    assert_eq!(ui.keys("3"), []);
    assert_shows(&ui, &[GONE]);
}

#[test]
fn a_pull_request_without_a_story_has_nothing_to_move() {
    let mut data = snapshot();
    let mut prs = data.prs.iter_mut();
    prs.find(|x| x.id.number == 88)
        .expect("a pull request")
        .story = None;
    for mut ui in [detail(data.clone(), pr(88)), list(data, &[pr(88)])] {
        assert_eq!(ui.keys("m"), []);
        assert_shows(
            &ui,
            &["This belongs to no story, so there is nothing to move."],
        );
    }
}
