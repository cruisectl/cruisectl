//! What the frame around the screens shows.

use cruisectl::domain::{Readiness, Snapshot, Sprint};
use cruisectl::protocol::ActionOutcome;
use cruisectl::ui::app::App;
use cruisectl::ui::keymap::KeyMap;
use cruisectl::ui::theme::Theme;
use jiff::{civil::date, tz};
use ratatui::style::{Color, Modifier};

use super::lists::without_data;
use super::support::*;

const TABS: &str = "[My work 6] Board  Backlog  Pipelines  Agents 2  Log ";

fn header(snapshot: Snapshot) -> String {
    header_in(80, snapshot)
}

fn header_in(width: u16, snapshot: Snapshot) -> String {
    let mut ui = Ui::showing(snapshot);
    ui.size.0 = width;
    ui.lines().swap_remove(0)
}

fn real() -> Snapshot {
    Snapshot {
        demo: false,
        ..snapshot()
    }
}

fn with_sprint(change: impl Fn(&mut Sprint)) -> String {
    let mut data = snapshot();
    data.sprints.iter_mut().for_each(change);
    header(data)
}

#[test]
fn the_head_and_the_foot_take_two_rows_each() {
    let ui = Ui::showing(real());
    let lines = ui.lines();
    assert_eq!(lines[0], format!("{TABS}{:>26}", "Sprint 42, 4 days left"));
    assert_eq!(lines[1], "─".repeat(80));
    assert!(lines[2].starts_with(" Needs you"), "{}", ui.text());
    assert_eq!(lines[22].trim(), "");
    assert!(lines[23].contains("? Keys"), "{}", ui.text());
}

/// The brackets say it in a terminal without colors, and to a screen reader.
#[test]
fn the_open_screen_stands_in_brackets() {
    let mut ui = Ui::demo();
    for (command, open) in [
        (":work", "[My work 6] Board  Backlog "),
        (":board", " My work 6 [Board] Backlog "),
        (":agents", " Pipelines [Agents 2] Log "),
        (":log", " Agents 2 [Log]"),
    ] {
        ui.command(command);
        let head = ui.lines().swap_remove(0);
        assert!(head.contains(open), "{head}");
        assert_eq!(head.matches('[').count(), 1, "{head}");
        // A detail view and the help belong to it.
        ui.keys("?");
        assert_eq!(ui.lines()[0], head);
        ui.key(ESC);
    }
}

/// All of it, also the number, or the mark has a hole.
#[test]
fn the_open_screen_is_marked_without_relying_on_color() {
    let mut ui = Ui::demo();
    ui.app = ui.app.with_theme(Theme::new(false));
    for (command, open) in [(":work", "[My work 6]"), (":agents", "[Agents 2]")] {
        ui.command(command);
        let buffer = ui.buffer();
        let is_marked = |x: &u16| buffer[(*x, 0)].modifier.contains(Modifier::REVERSED);
        let tabs = (0..60).filter(is_marked);
        let marked: String = tabs.map(|x| buffer[(x, 0)].symbol()).collect();
        assert_eq!(marked, open);
    }
}

#[test]
fn a_number_says_how_much_needs_you_or_is_at_work() {
    let mut data = real();
    data.prs.clear();
    data.sessions.clear();
    data.runs.clear();
    for story in &mut data.stories {
        story.readiness = Readiness::Ready;
    }
    let quiet = header(data.clone());
    assert!(quiet.starts_with("[My work] Board "), "{quiet}");
    assert!(quiet.contains(" Agents  Log "), "{quiet}");

    data.stories.truncate(1);
    data.stories[0].readiness = Readiness::Unclear("no criteria".into());
    data.stories[0].status = status("To Do");
    data.stories[0].assignee = Some(data.me.clone());
    data.stories[0].sprint = Some(data.sprints[0].id);
    let one = header(data);
    assert!(one.starts_with("[My work 1] Board "), "{one}");
}

#[test]
fn only_the_demo_says_demo() {
    assert!(header(snapshot()).ends_with("  DEMO   4 days left"));
    assert!(!header(real()).contains("DEMO"));
}

#[test]
fn the_days_left_are_counted_to_the_end_of_the_sprint() {
    for (ends, expected) in [
        (Some(date(2026, 3, 11)), "1 day left"),
        (Some(date(2026, 3, 10)), "last day"),
        (Some(date(2026, 3, 9)), "ended"),
    ] {
        let header = with_sprint(|sprint| sprint.ends = ends);
        assert!(header.contains(expected), "{expected} in {header}");
    }
    let open_end = with_sprint(|sprint| sprint.ends = None);
    assert!(!open_end.contains("left"), "{open_end}");
}

#[test]
fn the_days_left_do_not_depend_on_your_time_zone() {
    // The end of a sprint is a date in UTC, and at noon in UTC it is already
    // tomorrow on Kiritimati.
    let mut ui = Ui::fresh();
    ui.app = App::new(KeyMap::default()).with_time_zone(tz::offset(14).to_time_zone());
    ui.app
        .on_message(cruisectl::protocol::ToUi::Snapshot(Box::new(snapshot())));

    assert!(ui.shows("4 days left"), "{}", ui.text());
}

#[test]
fn a_missing_sprint_is_named() {
    let header = with_sprint(|sprint| sprint.active = false);

    assert!(header.contains("No active sprint"), "{header}");
}

/// What is left of a name that is cut has to say something. How long the sprint still
/// goes counts more.
#[test]
fn the_name_of_the_sprint_gives_way() {
    let long = |width| {
        let mut data = real();
        for sprint in &mut data.sprints {
            sprint.name = "Payments 日本語 ".repeat(20);
        }
        // The second cell of a wide character is a space here.
        header_in(width, data).replace("日 本 語 ", "日本語")
    };
    assert!(long(160).ends_with(", 4 days left"), "{}", long(160));
    assert!(long(160).contains("Payments 日本語 Pay"), "{}", long(160));
    assert!(long(160).contains("…, 4 days"), "{}", long(160));
    assert!(long(80).contains("  Payments"), "{}", long(80));
    // The demo has less room, because it always says that it is one.
    assert!(!header(snapshot()).contains("Sprint"));
    assert!(long(80).starts_with(TABS), "{}", long(80));
}

#[test]
fn names_from_jira_are_cleaned() {
    let mut data = real();
    for sprint in &mut data.sprints {
        sprint.name = "Sp\x1b[31mrint\n9\u{202e}".into();
    }
    let header = header_in(160, data);
    assert!(header.contains("Sp[31mrint 9, 4 days left"), "{header}");
}

#[test]
fn before_the_first_sync_the_header_claims_nothing() {
    let unknown = Snapshot {
        synced_at: None,
        ..without_data(real())
    };
    let shown = header_in(160, unknown.clone());
    assert_eq!(
        shown.trim_end(),
        "[My work] Board  Backlog  Pipelines  Agents  Log"
    );

    // What is there is true.
    let known = Snapshot {
        sessions: snapshot().sessions,
        sprints: snapshot().sprints,
        ..unknown
    };
    let shown = header_in(160, known);
    assert!(shown.contains("Agents 2"), "{shown}");
    assert!(shown.contains("Sprint 42"), "{shown}");
}

#[test]
fn colors_are_used_unless_they_are_turned_off() {
    let colored = |color| {
        let mut ui = Ui::with(App::new(KeyMap::default()).with_theme(Theme::new(color)));
        ui.app
            .on_message(cruisectl::protocol::ToUi::Snapshot(Box::new(snapshot())));
        let mut cells = ui.buffer().content.into_iter();
        cells.any(|cell| cell.fg != Color::Reset || cell.bg != Color::Reset)
    };

    assert!(colored(true));
    assert!(!colored(false));
}

#[test]
fn before_the_first_data_it_says_loading() {
    let ui = Ui::fresh();

    assert!(ui.shows("Loading..."));
    assert!(!ui.shows("available yet"), "{}", ui.text());
}

#[test]
fn problems_of_a_source_are_shown() {
    let ui = Ui::showing(Snapshot {
        problems: vec!["GitHub is\tslow.".into(), "Jira is slow.".into()],
        ..snapshot()
    });

    assert!(
        ui.bottom().contains("GitHub is slow. (1 more)"),
        "{}",
        ui.bottom()
    );
}

#[test]
fn the_same_failure_is_shown_once() {
    let mut ui = two_on_their_way();
    ui.app.on_message(failed(1, "Try again."));
    ui.app.on_message(failed(2, "Try again."));

    assert_eq!(ui.bottom().trim(), "Try again.");
    ui.keys("j");
    assert_eq!(ui.bottom(), "");
}

#[test]
fn an_outcome_without_a_text_leaves_the_message_line_alone() {
    let mut ui = two_on_their_way();
    for (id, text) in [(1, "Moved."), (2, "")] {
        ui.app
            .on_message(outcome(id, ActionOutcome::Done(text.into())));
    }

    assert_eq!(ui.bottom().trim(), "Moved.");
}

/// Many terminals show blue too dark on black, and yellow too bright on white.
#[test]
fn no_color_is_hard_to_read_on_dark_or_light() {
    let mut ui = Ui::demo();
    ui.size = (160, 45);
    let mut seen = Vec::new();
    for keys in [":work", ":board", ":pipelines", ":agents", ":work", "/pay"] {
        ui.command(keys);
        seen.extend(
            ui.buffer()
                .content
                .iter()
                .flat_map(|cell| [cell.fg, cell.bg]),
        );
        ui.key(ENTER);
        seen.extend(
            ui.buffer()
                .content
                .iter()
                .flat_map(|cell| [cell.fg, cell.bg]),
        );
        ui.key(ESC);
    }
    for color in [Color::Blue, Color::Yellow, Color::White, Color::Black] {
        assert!(!seen.contains(&color), "{color}");
    }
    assert!(seen.contains(&Color::Magenta), "what needs you stands out");
}
