//! What a row of a list looks like: arrow, sign, name, reason and age.

use cruisectl::domain::work::{Phase, Step};
use cruisectl::domain::{SessionState, Snapshot, StoryKey};
use cruisectl::ui::theme::{Theme, Tone};
use cruisectl::ui::{ScreenId, screens, signs};
use ratatui::buffer::Cell;
use ratatui::style::{Color, Modifier, Style};

use super::areas;
use super::lists::*;
use super::signs::on_white;
use super::support::*;

const LISTS: [&str; 6] = [
    ":work",
    ":backlog",
    ":pipelines",
    ":agents",
    ":log",
    ":queue",
];

fn drawn(theme: Theme, command: &str, data: Snapshot) -> Ui {
    let mut ui = open(command, data);
    ui.app = ui.app.with_theme(theme);
    ui
}

fn full() -> Snapshot {
    with_log(with_works(snapshot()))
}

/// The first cell of a text in the row that has another one.
fn cell(ui: &Ui, row: &str, text: &str) -> Cell {
    let y = u16::try_from(line_of(ui, row)).expect("a row");
    let mut places = ui.places_of(text).into_iter();
    let at = places.find(|at| at.1 == y);
    let at = at.unwrap_or_else(|| panic!("no {text:?} beside {row:?} in\n{}", ui.text()));
    ui.buffer()[at].clone()
}

fn color(style: Style) -> Color {
    style.fg.expect("a color")
}

fn arrows(ui: &Ui) -> usize {
    ui.text().matches(signs::CURSOR).count()
}

/// A screen reader finds the row by it, and so does who sees no colors.
#[test]
fn one_arrow_stands_before_the_chosen_row() {
    for command in LISTS.into_iter().chain([":board"]) {
        let mut ui = open(command, full());
        for keys in ["", "j", "G", "k"] {
            ui.keys(keys);
            assert_eq!(arrows(&ui), 1, "{command} {keys}\n{}", ui.text());
        }
    }
}

#[test]
fn the_chosen_row_is_bold_and_keeps_its_colors() {
    let theme = on_white();
    let mut ui = drawn(theme, ":work", full());
    go_to(&mut ui, "PAY-142");
    let of = |text| cell(&ui, "PAY-142", text);
    let looks = |cell: Cell| (cell.fg, cell.modifier);
    let ask = color(theme.sign(Tone::Ask));
    assert_eq!(looks(of("❯")), (color(theme.here()), Modifier::BOLD));
    assert_eq!(looks(of("!")), (ask, Modifier::BOLD));
    assert_eq!(looks(of("your check")), (ask, Modifier::BOLD));
    // Pale text there would be the one thing that is hard to read.
    assert_eq!(looks(of("35m")), (Color::Reset, Modifier::BOLD));
    assert_eq!(cell(&ui, "PAY-139", "8m").fg, color(theme.dim()));
}

#[test]
fn names_are_bold_and_titles_are_not() {
    let ui = drawn(on_white(), ":work", full());
    let is_bold = |text| cell(&ui, "PAY-139", text).modifier.contains(Modifier::BOLD);
    assert!(is_bold("PAY-139"));
    assert!(!is_bold("Rename"));
}

/// The same story never has another sign on the board.
#[test]
fn my_work_has_the_signs_of_the_board() {
    let work = open(":work", full());
    let mut board = open(":board", full());
    board.size = (200, 60);
    let mut looked_at = 0;
    for line in work.lines().iter().skip(2) {
        let line = line.replace('❯', " ");
        let mut words = line.split_whitespace();
        let (Some(sign), Some(key)) = (words.next(), words.next()) else {
            continue;
        };
        if key.starts_with("PAY-") {
            let same = board.shows(&format!("{sign} {key}"));
            assert!(same, "{sign} {key}\n{}", board.text());
            looked_at += 1;
        }
    }
    assert_eq!(looked_at, 9, "{}", work.text());
}

#[test]
fn runs_have_signs_in_my_work_too() {
    let ui = open(":work", snapshot());
    assert_shows(&ui, &["✗ run      Nightly e2e", "! run      Deploy prod"]);
}

/// The eye goes to what is still open.
#[test]
fn what_is_finished_is_quiet_but_not_its_sign() {
    let theme = on_white();
    let quiet = color(theme.dim());
    let doing = Phase::Doing(Step::Build);
    let works = [
        ("PAY-151", doing, None),
        ("PAY-148", Phase::Merged, None),
        ("PAY-139", Phase::Dropped, None),
    ];
    let data = showing_works(with_log(snapshot()), &works);
    for (command, row, sign, texts) in [
        (":pipelines", "#88", "✓", ["CI", "14 jobs"]),
        (":agents", "Retry failed", "✓", ["claude", "finished"]),
        (":queue", "PAY-148", "✓", ["Fix date", "merged"]),
        (":queue", "PAY-139", "–", ["Rename", "dropped"]),
    ] {
        let ui = drawn(theme, command, data.clone());
        for text in texts {
            assert_eq!(cell(&ui, row, text).fg, quiet, "{command} {text}");
        }
        if sign == "✓" {
            assert_eq!(cell(&ui, row, sign).fg, color(theme.good()));
        }
    }
    for (command, row, text) in [
        (":pipelines", "#85", "CI"),
        (":agents", "PAY-151", "claude"),
        (":queue", "PAY-151", "Add rate"),
        // In the backlog nothing else would tell why it is pale.
        (":backlog", "PAY-130", "Clean up"),
    ] {
        let ui = drawn(theme, command, data.clone());
        assert_eq!(cell(&ui, row, text).fg, Color::Reset, "{command} {text}");
    }
}

#[test]
fn the_chosen_row_is_never_quiet() {
    let mut ui = drawn(on_white(), ":pipelines", full());
    go_to(&mut ui, "#88");
    for text in ["CI", "14 jobs", "34m"] {
        assert_eq!(cell(&ui, "#88", text).fg, Color::Reset, "{text}");
    }
}

#[test]
fn a_failure_that_is_over_stays_in_normal_text() {
    let mut data = full();
    let mut sessions = data.sessions.iter_mut();
    let over = sessions.find(|x| x.state.is_over()).expect("one is over");
    over.state = SessionState::Failed("It broke".into());
    let theme = on_white();
    let ui = drawn(theme, ":agents", data);
    let of = |text| cell(&ui, "Retry failed", text).fg;
    assert_eq!(of("✗"), color(theme.danger()));
    assert_eq!(of("claude"), Color::Reset);
}

#[test]
fn without_colors_nothing_is_dimmed_or_reversed() {
    for command in LISTS.into_iter().chain([":board"]) {
        let ui = drawn(Theme::new(false), command, full());
        // Above are the tabs, below the keys.
        let cells = ui.buffer().content.clone();
        for cell in &cells[2 * 80..22 * 80] {
            let look = Modifier::DIM | Modifier::REVERSED;
            assert!(!cell.modifier.intersects(look), "{command} {cell:?}");
            assert_eq!(cell.fg, Color::Reset);
        }
    }
}

/// It says what to do, and the title is in the story.
#[test]
fn a_reason_is_whole_as_long_as_a_title_can_give_way() {
    let mut data = snapshot();
    for story in &mut data.stories {
        story.title = "A title that goes on and on, much longer than any window".into();
    }
    let long = "Maximilian Featherstone-Haugh";
    for person in data.prs.iter_mut().flat_map(|pr| &mut pr.reviewers) {
        person.person.name = long.into();
    }
    let ui = open(":work", data);
    assert_shows(&ui, &[&format!("waiting for {long}, late")]);
}

#[test]
fn what_waits_too_long_says_so_in_words() {
    let ui = open(":work", snapshot());
    assert_shows(&ui, &["waiting for Lena, late"]);
    let line = ui.lines().swap_remove(line_of(&ui, "PAY-133"));
    assert!(line.ends_with(" 5d"), "{line}");
}

#[test]
fn a_chosen_row_that_is_selected_has_both_signs() {
    let mut ui = open(":backlog", snapshot());
    ui.keys("v");
    assert_shows(&ui, &[" ❯ ■ PAY-155"]);
    ui.keys("j");
    assert_shows(&ui, &["   ■ PAY-155", " ❯   PAY-157"]);
}

/// There is one arrow, and it is where the keys go.
#[test]
fn behind_a_form_or_a_question_no_row_has_an_arrow() {
    for (command, keys) in [(":work", "w"), (":backlog", "w"), (":agents", "x")] {
        let mut ui = open(command, full());
        ui.keys(keys);
        let row = |line: &String| line.starts_with(" ❯");
        assert!(!ui.lines().iter().any(row), "{}", ui.text());
    }
}

/// The number at the top counts everything that needs the user, not only agents.
#[test]
fn without_a_question_the_agents_say_whose_there_is_none() {
    let ui = open(":agents", snapshot());
    assert_shows(&ui, &["No agent waits for you."]);
}

/// Every text of a list begins in the same column.
#[test]
fn names_begin_in_the_sixth_column_of_all_lists() {
    for (command, name) in [
        (":work", "PAY-139"),
        (":backlog", "PAY-155"),
        (":pipelines", "Nightly"),
        (":agents", "copilot"),
        (":queue", "PAY-155"),
    ] {
        let ui = open(command, full());
        assert_eq!(ui.place_of(name).0, 5, "{command}\n{}", ui.text());
    }
}

/// The part of a window of 40 columns and 12 rows that a list gets.
#[test]
fn rows_stay_readable_in_a_very_small_window() {
    // The report has no rows before the engine has answered.
    let lists = screens::all()
        .into_iter()
        .filter(|page| !matches!(page.id, ScreenId::Board | ScreenId::Report));
    for page in lists {
        let (shown, _) = areas::draw(&page, &full(), (38, 8));
        let name = page.name.to_lowercase().replace(' ', "_");
        insta::assert_snapshot!(format!("{name}_38x8"), lines(&shown).join("\n"));
    }
}

/// Cut, all keys would look the same.
#[test]
fn keys_stay_whole_in_a_very_small_window() {
    let lists = [ScreenId::Work, ScreenId::Backlog, ScreenId::Queue];
    let pages = screens::all().into_iter();
    for page in pages.filter(|page| lists.contains(&page.id)) {
        let (shown, _) = areas::draw(&page, &full(), (38, 8));
        let shown = lines(&shown).join("\n");
        assert!(
            shown.contains("PAY-1") && !shown.contains("PAY-1…"),
            "{shown}"
        );
    }
}

/// It leads to the story. The name of a workflow can be guessed from its beginning.
#[test]
fn beside_the_details_a_run_keeps_the_key_of_its_story() {
    let mut ui = open(":pipelines", snapshot());
    ui.size = (100, 24);
    assert_shows(&ui, &["#90 PAY-148 ", "#85 PAY-139 ", "Deploy product…"]);
}

#[test]
fn on_the_board_the_arrow_moves_to_the_other_column() {
    let mut ui = open(":board", snapshot());
    ui.size = (160, 45);
    let mut places = vec![ui.place_of(signs::CURSOR)];
    for key in ["l", "h"] {
        ui.keys(key);
        assert_eq!(arrows(&ui), 1, "{}", ui.text());
        places.push(ui.place_of(signs::CURSOR));
    }
    assert!(places[1].0 > places[0].0, "{places:?}");
    assert_eq!(places[2], places[0]);
}

/// The work of a pull request without a story on the board.
#[test]
fn a_pull_request_of_its_own_has_a_sign() {
    let mut data = snapshot();
    data.stories.retain(|x| x.key != StoryKey("PAY-139".into()));
    let ui = open(":work", data);
    let current = ui
        .lines()
        .into_iter()
        .find(|line| line.contains("commented"));
    let current = current.unwrap_or_else(|| panic!("{}", ui.text()));
    assert!(current.contains(" ! "), "{current}");
}
