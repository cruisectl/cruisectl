//! What a row of a list looks like: arrow, sign, name, reason and age.

use std::collections::BTreeSet;

use cruisectl::domain::work::{Change, Hold, LeftOver, Phase, Step};
use cruisectl::domain::{
    Actor, Cleanliness, Flaw, Limit, SessionState, Snapshot, StoryKey, Wants, Why,
};
use cruisectl::ui::theme::{Theme, Tone};
use cruisectl::ui::{ScreenId, screens, signs};
use ratatui::buffer::Cell;
use ratatui::style::{Color, Modifier, Style};

use super::areas;
use super::lists::*;
use super::signs::on_white;
use super::split_support::Split;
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

/// The sign and the reason of a row of My work.
fn sign_and_reason(ui: &Ui, row: &str, reason: &str) -> String {
    let line = ui.lines().swap_remove(line_of(ui, row));
    assert!(line.contains(reason), "no {reason:?} in {line:?}");
    let sign = line.replace(signs::CURSOR, " ");
    let sign = sign.trim_start().chars().next().expect("a sign");
    format!("{sign} {reason}")
}

/// On the board, the words for its signs stand on the card. Here a row has only one reason.
#[test]
fn a_sign_says_the_same_as_the_reason_beside_it() {
    let wants = |wants| {
        SessionState::Waiting(Why {
            wants,
            text: String::new(),
        })
    };
    let limit = |goes_on| {
        SessionState::Limited(Limit {
            text: String::new(),
            goes_on,
        })
    };
    let quiet_since = Some(now());
    for (state, expected) in [
        (SessionState::Finished, "! your check"),
        (wants(Wants::Permission), "? agent asks"),
        (wants(Wants::Turn), "? your turn"),
        (wants(Wants::GoOn), "! limit is over"),
        (limit(false), "! usage limit"),
        (SessionState::Stalled, "! agent stalled"),
        (SessionState::Failed(String::new()), "✗ agent failed"),
        (SessionState::Working, "● copilot works"),
        (
            SessionState::Running { quiet_since: None },
            "● copilot runs",
        ),
        (SessionState::Running { quiet_since }, "~ copilot is quiet"),
        (limit(true), "○ copilot waits for its usage limit"),
    ] {
        let mut data = snapshot();
        for session in &mut data.sessions {
            session.state = state.clone();
        }
        // What is broken there has no word in this row.
        for pr in &mut data.prs {
            let flaws = vec![Flaw::CheckFailed("unit tests".into())];
            pr.clean = Cleanliness::NotClean {
                flaws,
                gaps: Vec::new(),
            };
        }
        let ui = open(":work", data);
        let reason = expected.split_once(' ').expect("a sign").1;
        assert_eq!(sign_and_reason(&ui, "PAY-148", reason), expected);
        let comment = sign_and_reason(&ui, "PAY-139", "Jonas commented");
        assert_eq!(comment, "! Jonas commented");
        let waits = sign_and_reason(&ui, "PAY-133", "waiting for Lena");
        assert_eq!(waits, "○ waiting for Lena");
    }
}

/// Such as one of a board that isn't shown.
#[test]
fn a_work_without_its_story_has_a_sign_too() {
    let doing = Phase::Doing(Step::Build);
    let works = [
        ("OLD-1", doing, None),
        ("OLD-2", doing, Some(Hold::AskPush)),
        ("OLD-3", Phase::Queued, None),
    ];
    let mut ui = open(":work", showing_works(snapshot(), &works));
    ui.size = (120, 40);
    for start in ["● OLD-1 ", "? OLD-2 ", "○ OLD-3 "] {
        assert_shows(&ui, &[start]);
    }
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

/// Somebody still has to look at it.
#[test]
fn what_is_over_but_left_something_behind_is_not_quiet() {
    let works = [
        ("PAY-151", Phase::Doing(Step::Build), None),
        ("PAY-148", Phase::Merged, None),
    ];
    let mut data = showing_works(snapshot(), &works);
    for work in data.works.iter_mut().flatten() {
        work.left = Some(LeftOver {
            change: Change::Yes,
            ..LeftOver::default()
        });
    }
    let mut over = data.sessions.iter_mut().filter(|x| x.state.is_over());
    let over = over.next().expect("one is over");
    over.notes = vec!["Its last changes aren't pushed.".into()];
    for (command, row, texts) in [
        (":queue", "PAY-148", ["Fix date", "merged"]),
        (":agents", "Retry failed", ["claude", "Retry failed"]),
    ] {
        let mut ui = drawn(on_white(), command, data.clone());
        // Another row is the chosen one.
        ui.keys("gg");
        for text in texts {
            let cell = cell(&ui, row, text);
            assert_eq!(cell.fg, Color::Reset, "{command} {text}");
        }
    }
}

#[test]
fn a_selected_row_is_easy_to_see() {
    let theme = on_white();
    let mut ui = drawn(theme, ":backlog", snapshot());
    ui.keys("vj");
    let sign = cell(&ui, "PAY-155", signs::SELECTED);
    assert_eq!(sign.fg, theme.title().fg.unwrap_or(Color::Reset));
    assert_ne!(sign.fg, color(theme.dim()));
    assert!(sign.modifier.contains(Modifier::BOLD));
}

#[test]
fn all_lines_of_a_long_entry_are_bold() {
    let mut data = with_log(snapshot());
    let long = "A word and another one ".repeat(12);
    data.log
        .insert(0, log_entry(0, Actor::Me, &long, "PAY-139", "done"));
    let mut ui = drawn(on_white(), ":log", data);
    ui.keys("gg");
    let places = ui.places_of("another");
    let lines: BTreeSet<u16> = places.iter().map(|place| place.1).collect();
    assert!(lines.len() > 1, "{}", ui.text());
    for place in places {
        let cell = &ui.buffer()[place];
        assert!(cell.modifier.contains(Modifier::BOLD), "{place:?}");
    }
}

#[test]
fn a_group_whose_name_is_too_long_says_so() {
    let mut data = snapshot();
    for sprint in &mut data.sprints {
        sprint.name = "A sprint with a name that never seems to end".into();
    }
    let mut pages = screens::all().into_iter();
    let page = pages.find(|page| page.id == ScreenId::Backlog);
    let (shown, _) = areas::draw(&page.expect("a page"), &data, (30, 12));
    let shown = lines(&shown).join("\n");
    assert!(shown.contains("A sprint with a name that nev…"), "{shown}");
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
fn a_reason_is_whole_as_long_as_the_titles_keep_some_room() {
    let mut data = snapshot();
    for story in &mut data.stories {
        story.title = "A title that goes on and on, much longer than any window".into();
    }
    let long = "Maximilian Stone";
    for person in data.prs.iter_mut().flat_map(|pr| &mut pr.reviewers) {
        person.person.name = long.into();
    }
    let ui = open(":work", data);
    assert_shows(&ui, &[&format!("waiting for {long}, late")]);
}

/// All rows share the columns.
#[test]
fn one_long_reason_leaves_the_other_rows_their_titles() {
    let long = "Deploy documentation and examples of all services to production";
    let mut data = snapshot();
    let mut runs = data.runs.iter_mut();
    let nightly = runs.find(|run| run.workflow == "Nightly e2e");
    nightly.expect("a failed run").workflow = long.into();
    let mut ui = open(":work", data);
    for width in [80, 100] {
        ui.size = (width, 24);
        assert_shows(&ui, &["Token refresh  ", "Audit log endpoint  "]);
        // The titles need more than that only in the row of the run itself.
        assert_shows(&ui, &["Deploy documentatio", "your check"]);
    }
}

#[test]
fn what_waits_too_long_says_so_in_words() {
    let theme = on_white();
    let ui = drawn(theme, ":work", snapshot());
    assert_shows(&ui, &["waiting for Lena, late"]);
    let line = ui.lines().swap_remove(line_of(&ui, "PAY-133"));
    assert!(line.ends_with(" 5d"), "{line}");
    // Somebody else is late. The user has nothing to do, but should be able to read it.
    let late = cell(&ui, "PAY-133", "waiting for Lena");
    assert_eq!(late.fg, Color::Reset);
}

/// Whoever commented wasn't late.
#[test]
fn an_answer_that_the_user_owes_is_what_is_late() {
    let mut data = snapshot();
    for remark in data.prs.iter_mut().flat_map(|pr| &mut pr.remarks).flatten() {
        remark.at = ago(9 * 24 * 60);
    }
    let ui = open(":work", data);
    assert_shows(&ui, &["Jonas commented, answer late"]);
}

#[test]
fn the_filter_finds_what_is_late() {
    let mut ui = open(":work", snapshot());
    ui.keys("/late");
    assert_shows(&ui, &["PAY-133"]);
    assert!(!ui.shows("PAY-139"), "{}", ui.text());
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
    let is_behind = |line: &String| !line.starts_with('━');
    for (command, keys) in [(":work", "w"), (":backlog", "w"), (":agents", "x")] {
        let mut ui = open(command, full());
        ui.keys(keys);
        let row = |line: &String| line.starts_with(" ❯");
        let lines = ui.lines();
        let behind = lines.iter().take_while(|line| is_behind(line));
        assert!(!behind.into_iter().any(row), "{}", ui.text());
    }
}

/// With panes, the keys go to one of them.
#[test]
fn only_the_pane_with_the_focus_has_an_arrow() {
    let mut split = Split::columns((160, 30), &["alpha"]);
    split.list_beside('v');
    split.keys("/PAY-151");
    split.key(ENTER);
    split.keys("gs");
    split.window("h");
    split.key(ESC);
    let rows = |split: &Split| {
        let lines = split.ui.lines().into_iter();
        let halves = lines.map(|line| {
            let half = |from| line.chars().skip(from).take(80).collect::<String>();
            [half(0), half(80)]
        });
        // Down to a question, which has the whole width.
        let is_question = |x: &[String; 2]| x.iter().all(|half| half.starts_with('━'));
        let halves: Vec<_> = halves.take_while(|x| !is_question(x)).collect();
        [0, 1].map(|side| halves.iter().filter(|x| x[side].contains('❯')).count())
    };
    let first = rows(&split);
    split.window("l");
    let second = rows(&split);
    assert_eq!((first, second), ([1, 0], [0, 1]), "{}", split.ui.text());
    split.window("h");
    split.keys("x");
    assert_eq!(rows(&split), [0, 0], "{}", split.ui.text());
}

#[test]
fn a_list_beside_the_terminal_that_gets_the_keys_has_no_arrow() {
    let mut split = Split::columns((160, 30), &["alpha"]);
    split.list_beside('v');
    assert_eq!(arrows(&split.ui), 1, "{}", split.ui.text());
    split.window("h");
    assert_eq!(arrows(&split.ui), 0, "{}", split.ui.text());
}

/// The number at the top counts everything that needs the user, not only agents.
#[test]
fn without_a_question_the_agents_say_whose_there_is_none() {
    for command in [":agents", ":queue"] {
        let works = [("PAY-151", Phase::Doing(Step::Build), None)];
        let ui = open(command, showing_works(snapshot(), &works));
        assert_shows(&ui, &["No agent waits for you."]);
    }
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
    // The report and the slides have no rows before the engine has answered.
    let others = [ScreenId::Board, ScreenId::Report, ScreenId::Slides];
    let lists = screens::all()
        .into_iter()
        .filter(|page| !others.contains(&page.id));
    for page in lists {
        let (shown, _) = areas::draw(&page, &full(), (38, 8));
        let name = page.name.to_lowercase().replace(' ', "_");
        insta::assert_snapshot!(format!("{name}_38x8"), lines(&shown).join("\n"));
    }
}

/// Cut, all keys would look the same.
#[test]
fn keys_stay_whole_in_a_very_small_window() {
    let lists = [
        ScreenId::Work,
        ScreenId::Backlog,
        ScreenId::Agents,
        ScreenId::Queue,
    ];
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
    assert_shows(&ui, &["#90 PAY-148 ", "#85 PAY-139 ", "Deploy product"]);
}

/// What failed is why somebody looks at the row.
#[test]
fn a_run_says_what_failed_for_longer_than_its_branch() {
    let mut data = snapshot();
    let long = "feature/a-very-long-name-of-a-branch-that-goes-on";
    for run in &mut data.runs {
        run.branch = long.into();
        for job in run.jobs.iter_mut().flatten() {
            job.name = format!("{} of refunds", job.name);
        }
        run.workflow = format!("{} of the whole company", run.workflow);
    }
    let ui = open(":pipelines", data);
    assert_shows(&ui, &["unit tests of refunds "]);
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
