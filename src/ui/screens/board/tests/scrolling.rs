//! Columns with more cards than fit.

use crossterm::event::KeyCode;

use super::support::*;
use crate::domain::{Run, RunState, Snapshot, Story};

#[test]
fn a_column_scrolls_and_counts_what_is_hidden() {
    let mut ui = Ui::showing(tall_sprint(13), SMALL);
    assert!(ui.shows("↓ 4 below"), "{}", ui.text());
    assert!(!ui.shows("above"));

    ui.keys("jjjjjjjjj");
    assert_eq!(ui.card().as_deref(), Some("PAY-10"));
    assert!(ui.shows("↑ 1 above "), "{}", ui.text());
    assert!(ui.shows(" ↓ 3 below"), "{}", ui.text());
    ui.keys("G");
    assert!(ui.shows("↑ 4 above"));
    assert!(!ui.shows("below"));
}

/// The last card of a page stays in view as the first of the next one.
#[test]
fn a_page_is_as_long_as_the_column() {
    let mut ui = Ui::showing(tall_sprint(30), SMALL);
    ui.ctrl('f');
    assert_eq!(ui.card().as_deref(), Some("PAY-9"), "{}", ui.text());
    assert!(ui.shows("↑ 8 above "), "{}", ui.text());
    ui.ctrl('b');
    assert_eq!(ui.card().as_deref(), Some("PAY-9"));
    assert!(!ui.shows("above"), "{}", ui.text());
    ui.ctrl('b');
    assert_eq!(ui.card().as_deref(), Some("PAY-1"));
}

#[test]
fn a_page_turned_while_filtering_keeps_the_card_that_it_went_to() {
    let mut ui = Ui::showing(tall_sprint(30), SMALL);
    ui.filter("PAY-1");
    ui.ctrl('f');
    let card = ui.card();
    assert_ne!(card.as_deref(), Some("PAY-1"));
    ui.key(KeyCode::Esc);
    assert_eq!(ui.card(), card, "{}", ui.text());
}

#[test]
fn whoever_turns_the_pages_sees_every_card() {
    const COUNT: usize = 24;
    let snapshot = tall_sprint(COUNT);
    let stories = snapshot.stories.iter().cloned().map(|story| Story {
        title: "Words of a title ".repeat((story.rank as usize * 7) % 23),
        ..story
    });
    let snapshot = Snapshot {
        stories: stories.collect(),
        ..snapshot
    };
    for size in [SMALL, (100, 24), LARGE] {
        let mut ui = Ui::showing(snapshot.clone(), size);
        for (key, last) in [('f', COUNT), ('b', 1)] {
            let mut seen = ui.text();
            let last = Some(format!("PAY-{last}"));
            for _ in 0..COUNT {
                let before = hidden(&ui, "above");
                ui.ctrl(key);
                seen.push_str(&ui.text());
                let has_turned = hidden(&ui, "above") != before;
                assert!(has_turned || ui.card() == last, "{}", ui.text());
            }
            assert_eq!(ui.card(), last);
            for number in 1..=COUNT {
                assert!(seen.contains(&format!("PAY-{number} ")), "{key} {number}");
            }
        }
    }
}

#[test]
fn a_column_scrolls_by_a_card_and_takes_the_cursor_along_only_at_its_edge() {
    let mut ui = Ui::showing(tall_sprint(30), SMALL);
    ui.keys("j");
    ui.ctrl('e');
    assert!(ui.shows("↑ 1 above "), "{}", ui.text());
    assert_eq!(ui.card().as_deref(), Some("PAY-2"));
    ui.ctrl('e');
    assert_eq!(ui.card().as_deref(), Some("PAY-3"));
    ui.ctrl('y');
    assert!(ui.shows("↑ 1 above "), "{}", ui.text());
    assert_eq!(ui.card().as_deref(), Some("PAY-3"));
}

#[test]
fn the_card_of_the_cursor_goes_to_the_middle_of_its_column() {
    let mut ui = Ui::showing(tall_sprint(30), SMALL);
    ui.keys("14jzz");
    assert_eq!(ui.card().as_deref(), Some("PAY-15"));
    assert!(ui.shows("↑ 10 above "), "{}", ui.text());
    let (above, below) = (hidden(&ui, "above"), hidden(&ui, "below"));
    assert_eq!((14 - above, 30 - below - 15), (4, 4), "{}", ui.text());
    // There is nothing before the first card.
    ui.keys("ggjzz");
    assert!(!ui.shows("above"), "{}", ui.text());
    ui.keys("Gzz");
    assert!(!ui.shows("below"), "{}", ui.text());
}

#[test]
fn a_column_keeps_its_place_when_the_cursor_leaves_it() {
    let mut ui = Ui::showing(tall_sprint(30), LARGE);
    ui.keys("G");
    let above = ui.lines().last_chunk::<3>().map(|lines| lines[0].clone());
    ui.keys("l");

    let after = ui.lines().last_chunk::<3>().map(|lines| lines[0].clone());
    assert_eq!(above, after);
    assert!(ui.shows("PAY-30"));
}

/// The number before `word`, such as in `3 below`, or 0.
fn hidden(ui: &Ui, word: &str) -> usize {
    let text = ui.text();
    let words: Vec<&str> = text.split_whitespace().collect();
    let place = words.iter().position(|other| *other == word);
    let count = place.and_then(|place| words[place - 1].parse().ok());
    count.unwrap_or(0)
}

#[test]
fn cards_of_different_heights_scroll_with_the_cursor() {
    const COUNT: usize = 16;
    let snapshot = tall_sprint(COUNT);
    let stories = snapshot.stories.iter().cloned().map(|story| Story {
        title: "Words of a title ".repeat(story.rank as usize % 9),
        ..story
    });
    let snapshot = Snapshot {
        stories: stories.collect(),
        ..snapshot
    };
    for size in [SMALL, (100, 24), LARGE] {
        let mut ui = Ui::showing(snapshot.clone(), size);
        let down = (2..=COUNT).map(|number| ("j", number));
        let up = (1..COUNT).rev().map(|number| ("k", number));

        for (key, number) in down.chain(up) {
            ui.keys(key);
            assert_eq!(ui.card(), Some(format!("PAY-{number}")), "{}", ui.text());
            let visible = ui.text().matches("PAY-").count();
            let all = hidden(&ui, "above") + visible + hidden(&ui, "below");
            assert_eq!(all, COUNT, "{}", ui.text());
        }
    }
}

#[test]
fn a_card_that_is_too_tall_leaves_room_for_the_count() {
    let demo = demo_sprint();
    let failed = demo.runs[0].clone();
    // Each workflow gives the card one more reason.
    let runs = (1..=20).map(|id| Run {
        id,
        workflow: format!("Workflow {id}"),
        series: format!("workflow {id}"),
        branch: "main".into(),
        state: RunState::Failed,
        ..failed.clone()
    });
    let snapshot = Snapshot {
        runs: runs.collect(),
        sessions: Vec::new(),
        ..demo
    };
    let mut ui = Ui::showing(snapshot, (100, 24));
    ui.keys("lG");

    assert_eq!(ui.card().as_deref(), Some("PAY-148"));
    assert_eq!(hidden(&ui, "above"), 2, "{}", ui.text());
    ui.keys("h");
    assert_eq!(hidden(&ui, "above"), 2, "{}", ui.text());
}
