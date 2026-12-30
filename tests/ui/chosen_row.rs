//! The place of what is chosen, where the terminal's hidden cursor stays. Screen
//! readers read the line with it after an arrow key.

use crossterm::event::KeyCode::{self, Down, Left, Right, Up};
use cruisectl::domain::InputKind;
use ratatui::Terminal;
use ratatui::backend::{Backend, TestBackend};
use ratatui::buffer::Buffer;
use ratatui::layout::Position;

use super::ai_ideas::suggested;
use super::choosing::{field, needs};
use super::deploying::{self, environment};
use super::detail_support::{detail, pr};
use super::failing::{FAILED, why};
use super::split_support::{LARGE, Split};
use super::support::*;
use super::terminal_support::Running;
use super::{links, new_story_support, posts_support, runs, settling, starting};

/// The screen, and the cursor if it can be seen.
fn drawn(ui: &Ui) -> (Buffer, Option<Position>) {
    let (width, height) = ui.size;
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("a terminal");
    let drawn = terminal.draw(|frame| ui.app.draw(frame, now()));
    drawn.expect("drawn");
    // Without one, it stays in the corner, where nobody types.
    let seen = terminal.backend_mut().get_cursor_position();
    let seen = seen.expect("a place");
    let seen = (seen != Position::ORIGIN).then_some(seen);
    (terminal.backend().buffer().clone(), seen)
}

/// Whether the user sees the cursor in a text.
pub fn is_in_text(ui: &Ui) -> bool {
    drawn(ui).1.is_some()
}

/// The rest of the screen from the cursor to the right, whether it's hidden or not.
#[track_caller]
pub fn read(ui: &Ui) -> String {
    let (buffer, seen) = drawn(ui);
    let place = seen.or(ui.app.chosen_place());
    let place = place.unwrap_or_else(|| panic!("nothing is chosen in\n{}", ui.text()));
    let row = (place.x..buffer.area.width).map(|x| buffer[(x, place.y)].symbol());
    row.collect::<String>().trim().into()
}

/// Each key with what has to be under the cursor then.
#[track_caller]
fn walk(ui: &mut Ui, steps: &[(KeyCode, &str)]) {
    for (key, expected) in steps {
        ui.key(*key);
        let read = read(ui);
        assert!(
            read.starts_with(expected),
            "{key:?}: {read:?}\n{}",
            ui.text()
        );
    }
}

#[test]
fn in_a_list_it_is_the_chosen_row_in_both_directions() {
    for size in [(80, 24), (200, 60)] {
        let mut ui = Ui::demo();
        ui.size = size;
        ui.command(":backlog");
        walk(
            &mut ui,
            &[
                (Down, "❯   PAY-157"),
                (Down, "❯   PAY-158"),
                (Down, "❯   PAY-142"),
                (Up, "❯   PAY-158"),
                (Up, "❯   PAY-157"),
            ],
        );
    }
}

#[test]
fn in_a_list_that_scrolls_it_stays_on_the_chosen_row() {
    let mut ui = Ui::demo();
    ui.keys("G");
    walk(&mut ui, &[(Up, "❯ ○ PAY-133")]);
    ui.keys("gg");
    ui.command(":pipelines");
    let first = read(&ui);
    for _ in 0..4 {
        ui.key(Down);
    }
    assert_ne!(read(&ui), first);
    for _ in 0..4 {
        ui.key(Up);
    }
    assert_eq!(read(&ui), first);
}

#[test]
fn in_a_long_list_of_choices_it_scrolls_along() {
    let labels: Vec<String> = (1..=300).map(|n| format!("Version {n}.")).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let mut ui = two_on_their_way();
    ui.app
        .on_message(needs(1, vec![field("Fix version", &labels)]));
    ui.keys("G");
    assert!(read(&ui).contains("Version 300."), "{}", ui.text());
    ui.key(Up);
    assert!(read(&ui).contains("Version 299."), "{}", ui.text());

    // The next frame has other rows.
    ui.app.on_resize();
    assert_eq!(ui.app.chosen_place(), None);
}

#[test]
fn a_list_without_entries_has_no_place() {
    let mut ui = Ui::demo();
    ui.command("/nothing has this");
    ui.buffer();
    assert_eq!(ui.app.chosen_place(), None);

    // Only the names of its groups are left.
    let mut nothing = quiet_snapshot();
    nothing.stories.clear();
    nothing.prs.clear();
    nothing.runs.clear();
    let ui = Ui::showing(nothing);
    assert!(ui.shows("Nothing needs you."), "{}", ui.text());
    assert_eq!(ui.app.chosen_place(), None);
}

#[test]
fn on_the_board_it_is_the_chosen_card() {
    let mut ui = Ui::demo();
    ui.size = (160, 40);
    ui.command(":board");
    walk(
        &mut ui,
        &[
            (Down, "❯ ! PAY-157"),
            (Up, "❯ ○ PAY-155"),
            (Right, "❯ ! PAY-142"),
            (Down, "❯ ● PAY-151"),
            (Up, "❯ ! PAY-142"),
            (Left, "❯ ○ PAY-155"),
        ],
    );
}

#[test]
fn in_a_text_it_is_the_row_with_the_cursor() {
    let mut ui = Ui::demo();
    ui.command(":board");
    ui.key(Right);
    ui.key(ENTER);
    ui.read();
    for key in [Down, Down, Up] {
        ui.key(key);
        assert!(read(&ui).starts_with('❯'), "{key:?}\n{}", ui.text());
    }
}

#[test]
fn a_question_and_a_menu_take_it_from_the_list_behind() {
    let mut ui = Ui::showing(real_snapshot());
    ui.command(":shutdown");
    assert!(ui.shows("Please confirm"), "{}", ui.text());
    let place = ui.app.chosen_place().expect("a place");
    let title = ui.place_of("Please confirm");
    assert_eq!(place.y, title.1 + 1);

    let mut ui = Ui::demo();
    ui.right_click("PAY-142");
    ui.buffer();
    assert_eq!(ui.app.chosen_place(), None, "nothing in the menu yet");
    walk(
        &mut ui,
        &[(Down, "❯ 1"), (Down, "❯ 2"), (Down, "❯ 3"), (Up, "❯ 2")],
    );
}

#[test]
fn in_a_form_it_is_the_field_without_a_cursor_of_its_own() {
    let mut ui = new_story_support::form();
    // The title has a cursor that can be seen.
    assert!(is_in_text(&ui), "{}", ui.text());
    walk(&mut ui, &[(TAB, "❯Description")]);
    ui.key(Up);
    walk(&mut ui, &[(Up, "❯Type")]);

    let mut ui = starting::form();
    walk(&mut ui, &[(TAB, "❯ Story")]);
    // The instructions have a cursor that can be seen.
    ui.key(TAB);
    walk(&mut ui, &[(TAB, "❯ It also gets the rules")]);
    walk(&mut ui, &[(TAB, "❯ Start the agent"), (TAB, "❯ Repo")]);

    // A value of several rows has its name in the first one.
    let mut offer = starting::offer(starting::STORY);
    offer.repos[0].name = format!("shop/{}", "billing-".repeat(20));
    let mut ui = starting::with_form(offer);
    walk(&mut ui, &[(Up, "❯ Repo")]);

    let mut ui = detail(snapshot(), pr(88));
    ui.keys("p");
    walk(&mut ui, &[(TAB, "❯ Copilot")]);
}

#[test]
fn the_reason_of_a_failure_and_suggestions_have_one_too() {
    let mut ui = why(FAILED);
    let first = read(&ui);
    assert!(first.starts_with('❯'), "{first:?}");
    ui.key(Down);
    assert_ne!(read(&ui), first);
    ui.key(Up);
    assert_eq!(read(&ui), first);

    let mut ui = suggested();
    let steps = [
        (Down, "❯ [ ] Refund in parts"),
        (Down, "❯ [ ] Show the fee"),
        (Up, "❯ [ ] Refund in parts"),
    ];
    walk(&mut ui, &steps);
}

#[test]
fn in_the_output_of_a_program_it_is_the_row_where_the_user_reads() {
    let mut open = Running::typing("one\ntwo\nthree\n$ ", (80, 24));
    open.leave();
    open.ui.buffer();
    // The program has a cursor of its own, which the keys don't move now.
    assert_eq!(open.ui.app.chosen_place(), None);

    open.ui.key(Up);
    open.load();
    walk(&mut open.ui, &[(Up, "two"), (Up, "one"), (Down, "two")]);
}

#[test]
fn of_several_panes_only_the_one_with_the_keys_counts() {
    let mut split = Split::columns(LARGE, &["alpha"]);
    split.list_beside('v');
    assert!(split.ui.app.chosen_place().is_some(), "a list");
    split.window("h");
    split.ui.buffer();
    assert_eq!(split.ui.app.chosen_place(), None, "{}", split.ui.text());
}

type Open = fn() -> Ui;

/// The names that somebody can mention.
fn mention() -> Ui {
    let mut ui = posts_support::form();
    ui.keys("@");
    ui
}

/// Three environments, of which the first one is chosen.
fn approval() -> Ui {
    let names = [(5, "europe"), (6, "asia"), (7, "africa")];
    deploying::form("a", &names.map(|(id, name)| environment(id, name)))
}

/// Letters get into the text, so its cursor can be seen again with the next one.
#[test]
fn in_a_list_below_a_text_it_is_the_chosen_row_after_an_arrow() {
    let link = || links::form(snapshot());
    let lists: [(Open, &str, [&str; 3]); 4] = [
        (
            runs::begin,
            "Search > ",
            ["❯ Deploy", "❯ Deploy", "❯ Nightly"],
        ),
        (link, "Search > ", ["❯ PAY-142", "❯ No story", "❯ PAY-142"]),
        (approval, "Comment > ", ["❯ asia", "❯ africa", "❯ asia"]),
        (mention, "@", ["❯Lena", "❯Jonas", "❯Lena"]),
    ];
    for (open, name, [first, second, third]) in lists {
        let back: [fn(&mut Ui, &str); 4] = [
            |ui, _| drop(ui.keys("e")),
            |ui, _| drop(ui.app.on_paste("e")),
            |ui, _| drop(ui.key(Left)),
            |ui, name| {
                let (x, y) = ui.place_of(name);
                let columns = u16::try_from(name.len()).expect("short");
                ui.mouse(LEFT, (x + columns, y));
            },
        ];
        for (at, back) in back.into_iter().enumerate() {
            let mut ui = open();
            assert!(is_in_text(&ui), "{}", ui.text());
            walk(&mut ui, &[(Down, first), (Down, second), (Up, third)]);
            back(&mut ui, name);
            assert!(is_in_text(&ui), "{name} {at}\n{}", ui.text());
        }
    }

    // Nothing is left that the arrows could choose.
    for (open, ..) in [lists[0], lists[1]] {
        let mut ui = open();
        ui.keys("qqq");
        ui.key(Down);
        assert!(is_in_text(&ui), "{}", ui.text());
    }
    let mut ui = approval();
    walk(&mut ui, &[(Down, "❯ asia")]);
    deploying::later(&mut ui, |found| {
        found.waiting = vec![environment(5, "europe")];
    });
    assert!(is_in_text(&ui), "{}", ui.text());
    let mut ui = mention();
    walk(&mut ui, &[(Down, "❯Lena")]);
    ui.key(ESC);
    assert!(is_in_text(&ui), "{}", ui.text());
}

#[test]
fn in_a_form_without_a_text_it_is_what_the_arrows_move() {
    let sizes = ["small", "large"].map(runs::plain).to_vec();
    let inputs = [
        runs::input("size", InputKind::Choice(sizes)),
        runs::input("note", InputKind::Text),
        runs::input("dry", InputKind::Yes),
    ];
    let mut ui = runs::asked(&inputs);
    walk(&mut ui, &[(Up, "❯ size")]);
    ui.key(Down);
    assert!(is_in_text(&ui), "{}", ui.text());
    walk(&mut ui, &[(Down, "❯ dry")]);

    let mut others = [(5, "europe"), (6, "asia")].map(|(id, name)| environment(id, name));
    for other in &mut others {
        other.may_approve = Some(false);
    }
    let mut ui = deploying::form("x", &others);
    walk(&mut ui, &[(Down, "❯ asia"), (Up, "❯ europe")]);

    let mut ui = settling::weakened_page(vec![settling::workflow(40)]);
    let first = read(&ui);
    assert!(!first.is_empty(), "{}", ui.text());
    ui.key(Down);
    walk(&mut ui, &[(Down, "│ .github/workflows/ci.yml")]);
    ui.key(Up);
    ui.key(Up);
    assert_eq!(read(&ui), first);
}
