//! What can be seen of a story that is dragged: where it is, where it came from, where it
//! would go, and how it ended.

use crossterm::event::MouseEventKind::{ScrollDown, ScrollUp};
use cruisectl::domain::{Snapshot, Story, UnsavedStage};
use cruisectl::ui::theme::Theme;
use jiff::SignedDuration;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;
use unicode_width::UnicodeWidthStr;

use super::clicks_screens::many_columns;
use super::dragging::{carry, carry_to, tall};
use super::lists::*;
use super::new_story_support::unsaved;
use super::split_support::{DRAG, UP};
use super::support::*;

const WIDE: (u16, u16) = (160, 45);
const HELD: &str = "≡";

fn board_of(data: Snapshot) -> Ui {
    let mut ui = open(":board", data);
    ui.size = WIDE;
    ui
}

fn board() -> Ui {
    board_of(snapshot())
}

/// The text in the row that has this style at this place, as far as the style goes.
fn styled(ui: &Ui, at: (u16, u16), modifier: Modifier) -> String {
    styled_in(&ui.buffer(), at, modifier)
}

fn styled_in(buffer: &Buffer, (x, y): (u16, u16), modifier: Modifier) -> String {
    let has = |x: &u16| buffer[(*x, y)].modifier.contains(modifier);
    let cells = (x..buffer.area.width).take_while(has);
    cells.map(|x| buffer[(x, y)].symbol()).collect()
}

/// The label at the pointer. Other than the marks of a place, it names a story or several.
fn label(ui: &Ui) -> Option<(String, (u16, u16))> {
    let is_label = |text: &str| text.contains("PAY-") || text.contains("stories");
    let buffer = ui.buffer();
    let (width, height) = ui.size;
    // Behind the header.
    let mut places = (2..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    places.find_map(|at| {
        let text = styled_in(&buffer, at, Modifier::REVERSED);
        is_label(&text).then_some((text, at))
    })
}

/// With another place in the order.
fn ranked(key: &str, rank: u32) -> Snapshot {
    let mut data = snapshot();
    for story in &mut data.stories {
        story.rank *= 10;
        if story.key.0 == key {
            story.rank = rank;
        }
    }
    data
}

fn rank_of(key: &str) -> u32 {
    let data = snapshot();
    let mut stories = data.stories.iter();
    let story = stories.find(|story| story.key.0 == key);
    story.expect("a story").rank * 10
}

fn row_with(ui: &Ui, text: &str) -> usize {
    let mut lines = ui.lines().into_iter();
    let row = lines.position(|line| line.contains(text));
    row.unwrap_or_else(|| panic!("no {text}:\n{}", ui.text()))
}

fn rest(ui: &mut Ui, from: i64, tenths: i64) {
    for tenth in from..from + tenths {
        let at = now() + SignedDuration::from_millis(tenth * 100);
        ui.app.on_tick(at);
        ui.buffer();
    }
}

#[test]
fn the_story_in_hand_is_named_at_the_pointer() {
    for (open, to, says) in [
        (
            board as fn() -> Ui,
            "PAY-133",
            " PAY-155 goes to In Review ",
        ),
        (board, "PAY-158", " PAY-155 "),
        (tall, "PAY-142", " PAY-155 goes behind PAY-142 "),
        (tall, "PAY-161", " ✗ PAY-155 can't go here "),
        (tall, "Sprint 43  2", " PAY-155 goes to Sprint 43 "),
    ] {
        let mut ui = open();
        let (x, y) = carry(&mut ui, "PAY-155", to);
        let (text, at) = label(&ui).expect("a label");
        assert_eq!(text, says, "{}", ui.text());
        assert_eq!(at, (x + 2, y + 1), "{}", ui.text());
        ui.mouse(UP, (x, y));
        assert_eq!(label(&ui), None, "{}", ui.text());
    }
}

#[test]
fn the_label_stays_in_view_and_off_the_pointer() {
    for (open, size) in [
        (board as fn() -> Ui, WIDE),
        (board, (80, 24)),
        (tall, (80, 24)),
    ] {
        let (right, bottom) = (size.0 - 1, size.1 - 1);
        for at in [(right, 5), (right, bottom), (0, bottom), (3, 0), (40, 2)] {
            let mut ui = open();
            ui.size = size;
            carry_to(&mut ui, "PAY-155", at);
            let (text, (x, y)) = label(&ui).expect("a label");
            assert!(text.starts_with(' ') && text.ends_with(' '), "{text:?}");
            assert!(text.contains("PAY-155"), "{at:?} {text:?}");
            assert!((2..size.1 - 2).contains(&y), "{at:?} {x} {y}");
            assert_ne!(y, at.1, "{}", ui.text());
        }
    }
}

/// A terminal leaves out what comes behind half of a wide character.
#[test]
fn no_wide_character_is_cut_by_the_label() {
    let mut data = snapshot();
    for story in &mut data.stories {
        story.title = "漢字".repeat(20);
    }
    let mut ui = open(":backlog", data);
    let (_, y) = ui.place_of("PAY-142");
    for x in 30..34 {
        carry_to(&mut ui, "PAY-155", (x, y));
        let (_, (left, row)) = label(&ui).expect("a label");
        let before = ui.buffer()[(left - 1, row)].symbol().to_string();
        assert!(before.width() < 2 && left == x + 2, "{x}\n{}", ui.text());
        ui.key(ESC);
    }
}

#[test]
fn a_held_story_is_marked_where_it_came_from() {
    let mut ui = board();
    let from = ui.place_of("PAY-155");
    carry(&mut ui, "PAY-155", "PAY-133");
    for line in &ui.lines()[usize::from(from.1)..][..3] {
        assert!(line.trim_start().starts_with(HELD), "{line}");
    }
    assert_eq!(ui.text().matches(HELD).count(), 3);
    assert!(!ui.shows("❯"), "{}", ui.text());
    ui.key(ESC);
    assert!(!ui.shows(HELD), "{}", ui.text());
    assert!(cursor_row(&ui).contains("PAY-155"), "{}", ui.text());

    let mut ui = tall();
    carry(&mut ui, "PAY-155", "PAY-142");
    let row = row_with(&ui, HELD);
    assert!(ui.lines()[row].contains("PAY-155"), "{}", ui.text());
    assert_eq!(ui.text().matches(HELD).count(), 1);
    assert!(!ui.shows("❯"), "{}", ui.text());
}

#[test]
fn all_stories_that_go_along_are_marked() {
    let mut ui = tall();
    for story in ["PAY-161", "PAY-160"] {
        go_to(&mut ui, story);
        ui.keys("v");
    }
    // Only one of them can change its place in the list.
    carry(&mut ui, "PAY-161", "PAY-160");
    assert_eq!(ui.text().matches(HELD).count(), 1, "{}", ui.text());
    let to = ui.place_of("Sprint 42  act");
    ui.mouse(DRAG, to);
    assert_eq!(ui.text().matches(HELD).count(), 2, "{}", ui.text());
    let (text, _) = label(&ui).expect("a label");
    assert_eq!(text, " 2 stories go to Sprint 42 ");
}

/// The line is where the card stands after the drop.
#[test]
fn the_line_on_the_board_is_at_the_place_of_the_card() {
    let (first, second) = (rank_of("PAY-139"), rank_of("PAY-133"));
    for (rank, above, below) in [
        (first - 1, "In Review", "PAY-139"),
        (first + 1, "not proven: checks not finished", "PAY-133"),
        (second + 1, "not proven: checks missing", "PAY-129"),
        (9000, "Lena · your review", ""),
    ] {
        let mut ui = board_of(ranked("PAY-155", rank));
        let (x, _) = ui.place_of("In Review");
        carry_to(&mut ui, "PAY-155", (x, 40));
        let line = row_with(&ui, "═ Here ═");
        assert!(row_with(&ui, above) < line, "{rank}\n{}", ui.text());
        if !below.is_empty() {
            assert_eq!(line + 1, row_with(&ui, below), "{rank}\n{}", ui.text());
        }
        for key in ["PAY-139", "PAY-133", "PAY-129"] {
            assert!(ui.shows(key), "it covers no card\n{}", ui.text());
        }
    }
}

/// There is no free row then.
#[test]
fn a_column_that_is_just_full_has_its_end_further_down() {
    let mut data = ranked("PAY-155", 90_000);
    let find = |key: &str| {
        let mut stories = data.stories.iter();
        stories.find(|story| story.key.0 == key).expect(key).clone()
    };
    let more = Story {
        key: story_key("PAY-700"),
        rank: 80_000,
        status: find("PAY-139").status,
        ..find("PAY-158")
    };
    data.stories.push(more);
    let mut ends = Vec::new();
    for height in 24..30 {
        let mut ui = board_of(data.clone());
        ui.size = (120, height);
        if ui.shows("below") {
            continue;
        }
        let whole = ui.text().matches("nobody has it").count();
        let (x, _) = ui.place_of("In Review");
        carry_to(&mut ui, "PAY-155", (x, 5));
        let is_whole = ui.text().matches("nobody has it").count() == whole;
        let is_further = ui.shows("Here, further down");
        assert!(is_whole != is_further, "{height}\n{}", ui.text());
        ends.push(is_further);
    }
    assert!(ends.contains(&true) && ends.contains(&false), "{ends:?}");
}

/// The last row can say how many cards are below, also if the card before ends there.
#[test]
fn the_count_below_is_not_taken_for_a_free_row() {
    let mut data = long();
    let mut stories = data.stories.iter_mut();
    let story = stories.find(|story| story.key.0 == "PAY-142");
    story.expect("a story").rank = 1003;
    let mut seen = 0;
    for height in 24..45 {
        let mut ui = board_of(data.clone());
        ui.size = (130, height);
        let (x, _) = ui.place_of("PAY-157");
        carry_to(&mut ui, "PAY-142", (x, 12));
        if row_with(&ui, "═ Here") == usize::from(height) - 3 {
            seen += 1;
            assert!(ui.shows("Here, further down"), "{height}\n{}", ui.text());
        }
    }
    assert!(seen > 0);
}

#[test]
fn a_place_out_of_view_is_told() {
    let mut data = long();
    let mut stories = data.stories.iter_mut();
    let story = stories.find(|story| story.key.0 == "PAY-142");
    story.expect("a story").rank = 9000;
    let mut ui = board_of(data);
    let to = ui.place_of("PAY-157");
    carry_to(&mut ui, "PAY-142", to);
    let line = row_with(&ui, "═ Here, further down ═");
    assert_eq!(line, 42, "{}", ui.text());

    let mut ui = board_of(long());
    ui.keys("G");
    let to = ui.place_of("above");
    carry_to(&mut ui, "PAY-142", (to.0, 20));
    let line = row_with(&ui, "═ Here, further up ═");
    assert_eq!(line, 3, "{}", ui.text());
}

#[test]
fn the_column_that_it_goes_to_has_thick_sides() {
    let mut ui = board();
    let normal = ui.text().matches('│').count();
    let to = carry(&mut ui, "PAY-155", "PAY-133");
    let thick = ui.text().matches('┃').count();
    assert_eq!(thick, normal / 3 * 2, "{}", ui.text());
    // Not at its own one.
    let own = ui.place_of("PAY-158");
    ui.mouse(DRAG, own);
    assert!(!ui.shows("┃"), "{}", ui.text());
    ui.mouse(DRAG, to);
    ui.key(ESC);
    assert!(!ui.shows("┃"), "{}", ui.text());
}

#[test]
fn a_column_that_takes_no_card_keeps_its_thin_sides() {
    let mut data = snapshot();
    data.columns.retain(|column| column.name != "In Review");
    let mut ui = board_of(data);
    let to = ui.place_of("PAY-133");
    carry_to(&mut ui, "PAY-155", to);
    assert_shows(&ui, &["╌ Not here ╌"]);
    assert!(!ui.shows("┃"), "{}", ui.text());
}

/// A line of its own would move the rows under the pointer.
#[test]
fn in_the_backlog_the_row_above_the_gap_is_underlined() {
    for (story, to, above) in [
        ("PAY-155", "PAY-142", "PAY-142"),
        ("PAY-142", "PAY-157", "PAY-155"),
        ("PAY-142", "PAY-155", "Sprint 42  act"),
        ("PAY-161", "PAY-160", "Backlog  2"),
    ] {
        let mut ui = tall();
        let before = ui.lines();
        carry(&mut ui, story, to);
        let row = u16::try_from(row_with(&ui, above)).expect("a row");
        let line = styled(&ui, (1, row), Modifier::UNDERLINED);
        assert_eq!(line.chars().count(), 98, "{story} {to}\n{}", ui.text());
        // The name of a list begins at the edge and stays whole.
        assert!(line.starts_with('↓') || line.starts_with(above), "{line}");
        for (y, was) in before.iter().enumerate().skip(2).take(24) {
            let key = was.find("PAY-").map(|at| was[at..at + 7].to_string());
            let now = &ui.lines()[y];
            let is_covered = label(&ui).is_some_and(|(_, at)| usize::from(at.1) == y);
            assert!(is_covered || key.is_none_or(|key| now.contains(&key)));
        }
    }
}

/// Jira has no place for a draft, so it stays behind all others.
#[test]
fn over_a_draft_the_line_is_below_the_last_story_in_jira() {
    let draft = |id| (id, None, UnsavedStage::Writing);
    let mut ui = open(":backlog", unsaved(&[draft(7), draft(8)]));
    ui.size = (100, 30);
    let (_, last) = ui.place_of("PAY-161");
    for below in 1..3 {
        carry_to(&mut ui, "PAY-160", (20, last + below));
        assert_shows(&ui, &["PAY-160 goes to the end of the list."]);
        let line = styled(&ui, (1, last), Modifier::UNDERLINED);
        let is_marked = line.starts_with('↓') && line.contains("PAY-161");
        assert!(is_marked, "{below}\n{}", ui.text());
        ui.key(ESC);
    }
}

/// The row above it isn't in view, so there is nothing to underline.
#[test]
fn before_the_first_row_in_view_the_arrow_points_up() {
    let mut ui = open(":backlog", long());
    go_to(&mut ui, "PAY-930");
    let first = ui.lines()[2].clone();
    let at = first.find("PAY-9").expect("the list has scrolled");
    let onto = &first[at..at + 7];
    carry(&mut ui, "PAY-930", onto);
    assert_shows(&ui, &[&format!("PAY-930 goes before {onto}.")]);
    let row = ui.lines()[2].clone();
    assert!(row.trim_start().starts_with('↑'), "{}", ui.text());
}

#[test]
fn whoever_gives_up_reads_that_nothing_has_changed() {
    let stays = " PAY-155 stays where it was.";
    for open in [board as fn() -> Ui, tall] {
        let mut ui = open();
        carry(&mut ui, "PAY-155", "PAY-142");
        ui.key(ESC);
        assert_eq!(ui.bottom(), stays);
        // The other button does the same.
        let mut ui = open();
        carry(&mut ui, "PAY-155", "PAY-142");
        ui.mouse(RIGHT, (30, 10));
        assert_eq!(ui.bottom(), stays);
        // There is nothing to drop it on.
        let mut ui = open();
        let at = (0, 0);
        carry_to(&mut ui, "PAY-155", at);
        ui.mouse(UP, at);
        assert_eq!(ui.bottom(), stays);
        // The button is still down, but the drag is over.
        let mut ui = open();
        carry(&mut ui, "PAY-155", "PAY-142");
        ui.keys("j");
        assert_eq!(ui.bottom(), stays);
        let mut ui = open();
        carry(&mut ui, "PAY-155", "PAY-142");
        ui.app.on_resize();
        assert_eq!(ui.bottom(), stays);
        // A click is no drag.
        let mut ui = open();
        let at = ui.place_of("PAY-155");
        ui.mouse(LEFT, at);
        ui.mouse(UP, at);
        assert_eq!(ui.bottom(), "");
    }
}

#[test]
fn a_long_column_scrolls_at_its_edges() {
    let mut ui = board_of(long());
    ui.buffer();
    let x = ui.place_of("PAY-157").0;
    carry_to(&mut ui, "PAY-142", (x, 42));
    rest(&mut ui, 0, 1);
    assert!(ui.app.is_scrolling());
    rest(&mut ui, 1, 90);
    assert!(ui.shows("PAY-930"), "the end: {}", ui.text());
    assert!(!ui.app.is_scrolling());
    ui.mouse(DRAG, (x, 4));
    rest(&mut ui, 91, 90);
    assert!(ui.shows("PAY-157"), "{}", ui.text());
    assert!(!ui.app.is_scrolling());
    ui.key(ESC);
    assert_shows(&ui, &["❯ ! PAY-142"]);
}

/// The cursor would stay behind on another card.
#[test]
fn after_the_wheel_the_cursor_is_back_on_the_card() {
    for wheel in [ScrollDown, ScrollUp] {
        let mut ui = board_of(long());
        ui.size = (130, 30);
        if wheel == ScrollUp {
            ui.keys("G");
        }
        let line = cursor_row(&ui);
        let key = &line[line.find("PAY-").expect("a card")..][..7];
        let (x, y) = ui.place_of(key);
        carry_to(&mut ui, key, (x + 4, y));
        for _ in 0..12 {
            ui.mouse(wheel, (x + 4, 12));
            ui.buffer();
        }
        assert!(!ui.shows(HELD), "{key} is out of view\n{}", ui.text());
        ui.key(ESC);
        assert!(cursor_row(&ui).contains(key), "{key}\n{}", ui.text());
    }
}

/// A column changes most of the screen, so it takes longer than a row.
#[test]
fn a_column_comes_each_half_second() {
    let mut ui = board_of(many_columns());
    ui.size = (130, 30);
    carry_to(&mut ui, "PAY-155", (129, 15));
    let names = |ui: &Ui| ui.lines()[2].clone();
    let mut before = names(&ui);
    let mut steps = Vec::new();
    for tenth in 0..25 {
        rest(&mut ui, tenth, 1);
        if names(&ui) != before {
            before = names(&ui);
            steps.push(tenth);
        }
    }
    assert_eq!(steps, [3, 8, 13, 18, 23]);
}

#[test]
fn columns_out_of_view_come_at_the_edges_of_the_board() {
    let mut ui = board_of(many_columns());
    assert!(!ui.shows("Extra 9"), "{}", ui.text());
    carry_to(&mut ui, "PAY-155", (158, 20));
    rest(&mut ui, 0, 1);
    assert!(ui.app.is_scrolling());
    // One after the other, so that nobody loses the way.
    rest(&mut ui, 1, 5);
    assert!(ui.shows("In Progress"), "{}", ui.text());
    rest(&mut ui, 6, 70);
    assert!(ui.shows("Extra 9"), "{}", ui.text());
    assert!(!ui.shows("To Do"), "{}", ui.text());
    assert!(!ui.app.is_scrolling());
    let to = ui.place_of("Extra 8");
    ui.mouse(DRAG, to);
    assert_shows(&ui, &["PAY-155 goes to Extra 8."]);
    assert_eq!(ui.mouse(UP, to).len(), 1);
    // The cursor is on the card, which Jira hasn't moved yet.
    assert!(cursor_row(&ui).contains("PAY-155"), "{}", ui.text());

    // And back.
    carry_to(&mut ui, "PAY-155", (158, 20));
    rest(&mut ui, 80, 70);
    ui.mouse(DRAG, (1, 20));
    rest(&mut ui, 150, 70);
    assert!(ui.shows("To Do"), "{}", ui.text());
    assert!(!ui.app.is_scrolling());
}

/// The names scroll too where there is room for only one column.
#[test]
fn names_out_of_view_come_at_the_edges_of_a_small_window() {
    let mut ui = open(":board", many_columns());
    ui.buffer();
    let names = ui.place_of("In Progress").1;
    carry_to(&mut ui, "PAY-155", (78, names));
    rest(&mut ui, 0, 90);
    let to = ui.place_of("Extra 9");
    ui.mouse(DRAG, to);
    assert_shows(&ui, &["PAY-155 goes to Extra 9."]);
    ui.key(ESC);
    assert_shows(&ui, &["[To Do 3]"]);

    // The row below the names belongs to them.
    ui.keys("k");
    carry_to(&mut ui, "PAY-155", (78, names + 1));
    rest(&mut ui, 90, 60);
    assert!(ui.shows("Extra 9"), "{}", ui.text());
}

/// All of it is there in words, signs or lines.
#[test]
fn a_simple_terminal_without_colors_shows_the_same() {
    let theme = Theme::new(false).with_plain_signs(true);
    for (open, to, signs) in [
        (
            board as fn() -> Ui,
            "PAY-133",
            &["% o PAY-155", "= Here =", ":"][..],
        ),
        (tall, "PAY-142", &["%   PAY-155", "v   PAY-142"]),
        (tall, "PAY-161", &["x PAY-155 can't go here"]),
    ] {
        let mut ui = open();
        ui.app = ui.app.with_theme(theme);
        carry(&mut ui, "PAY-155", to);
        assert_shows(&ui, signs);
        assert!(ui.text().is_ascii(), "{}", ui.text());
    }
}
