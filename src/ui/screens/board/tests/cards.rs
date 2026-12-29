//! The layout of a card.

use ratatui::style::{Color, Modifier};

use super::support::*;
use crate::domain::fixtures::work;
use crate::domain::work::{Hold, Phase, WorkView};
use crate::domain::{
    BoardId, EditStage, IssueParts, JiraAccount, Person, Pr, Session, SessionState, Snapshot,
    Story, Unsaved, UnsavedEdit, UnsavedStage, Why, samples,
};
use crate::terminal::{Colors, Rgb};
use crate::ui::signs;
use crate::ui::theme::{Depth, Theme};

/// One card of the demo in the first column, in a window of this width.
fn demo_card(name: &str, width: u16) -> String {
    alone(demo_sprint(), name, width)
}

#[test]
fn a_card_shows_what_matters_now() {
    for (name, text) in [
        (
            "PAY-142",
            "! PAY-142 #88 5 pts / Retry failed webhooks / your check, 35m · clean",
        ),
        (
            "PAY-148",
            "● PAY-148 #90 2 pts / Fix date parsing / not clean: checks failed / copilot works",
        ),
        ("PAY-151", "● PAY-151 3 pts / Add rate limit / claude works"),
        (
            "PAY-133",
            "○ PAY-133 #83 5 pts / Audit log endpoint / late: 5d · waiting for Lena / not proven: checks missing",
        ),
        (
            "PAY-129",
            "! PAY-129 #91 3 pts / Token refresh / Lena · your review, 2h / not proven: checks missing",
        ),
        ("PAY-155", "○ PAY-155 3 pts / Cache customer lookup / ready"),
        (
            "PAY-158",
            "○ PAY-158 2 pts / Update API docs / nobody has it",
        ),
        (
            "PAY-130",
            "✓ PAY-130 1 pt / Clean up old jobs / Jonas · Released",
        ),
    ] {
        assert_eq!(demo_card(name, 160), text);
    }
}

/// Its story is already back in the sprint, but not in its old place.
#[test]
fn a_card_says_that_its_undo_is_not_finished() {
    let half_done = |name: &str, width| {
        let snapshot = Snapshot {
            pending: vec![key(name)],
            putting_back: vec![key(name)],
            ..demo_sprint()
        };
        alone(snapshot, name, width)
    };

    assert_eq!(
        half_done("PAY-151", 160),
        "● PAY-151 … 3 pts / Add rate limit / being put back · claude works"
    );
    // It stays when it gets narrow.
    let narrow = half_done("PAY-148", 80);
    assert!(narrow.contains("being put back"), "{narrow}");
}

#[test]
fn at_100_columns_the_status_still_fits() {
    assert_eq!(
        demo_card("PAY-148", 100),
        "● PAY-148 #90 2 pts / Fix date parsing / checks failed / copilot works"
    );
}

#[test]
fn the_number_of_the_pr_goes_first_when_it_gets_narrow() {
    let long = |snapshot: Snapshot| Snapshot {
        stories: vec![Story {
            points: Some(0.5),
            ..story("PAYMENTS-142", "To Do")
        }],
        prs: vec![Pr {
            story: Some(key("PAYMENTS-142")),
            ..snapshot.prs[0].clone()
        }],
        sprints: sprint(&[], &[]).sprints,
        ..snapshot
    };

    let wide = alone(long(demo_sprint()), "PAYMENTS-142", 160);
    let narrow = alone(long(demo_sprint()), "PAYMENTS-142", 120);

    assert!(wide.starts_with("○ PAYMENTS-142 #83 0.5 pts"), "{wide}");
    assert!(narrow.starts_with("○ PAYMENTS-142 0.5 pts /"), "{narrow}");
}

#[test]
fn a_long_title_takes_two_lines_at_most() {
    let snapshot = with(demo_sprint(), "PAY-155", |story| Story {
        title: "Cache the customer lookup so that invoices with many lines are fast".into(),
        points: None,
        ..story
    });

    assert_eq!(
        alone(snapshot, "PAY-155", 100),
        "○ PAY-155 / Cache the customer / lookup so that in… / ready"
    );
}

#[test]
fn a_wide_card_has_the_title_beside_the_key() {
    let long = "Cache the customer lookup so that invoices with many lines are fast. ".repeat(2);
    let snapshot = with(demo_sprint(), "PAY-142", |story| Story {
        title: long.clone(),
        status: samples::status("To Do"),
        rank: 0,
        ..story
    });
    let ui = Ui::showing(snapshot, SMALL);
    let (_, y) = find(&ui.buffer(), signs::CURSOR).expect("a card has the cursor");
    let lines = ui.lines();
    let card = &lines[usize::from(y)..];

    assert!(
        card[0].starts_with(" ❯ ! PAY-142  Cache the customer"),
        "{card:?}"
    );
    assert!(card[0].ends_with("  #88  5 pts"), "{card:?}");
    assert_eq!(card[0].chars().count(), 79, "up to the edge: {card:?}");
    let indent = " ".repeat(14);
    for (line, text) in card
        .iter()
        .skip(1)
        .zip(["lines are", "your check, 35m · clean"])
    {
        assert!(line.starts_with(&format!("{indent}{text}")), "{card:?}");
    }
    assert!(card[1].ends_with('…'), "{card:?}");
}

#[test]
fn a_name_is_only_shortened_to_make_room() {
    let named = |name: &str, width| {
        let snapshot = with(demo_sprint(), "PAY-142", |story| Story {
            assignee: Some(person(name)),
            ..story
        });
        alone(snapshot, "PAY-142", width)
    };

    let start = "! PAY-142 #88 5 pts / Retry failed webhooks";
    let both = format!("{start} / Maximilian Weber · your check, 35m / clean");
    assert_eq!(named("Maximilian Weber", 160), both);
    let below = format!("{start} / Maximilian Weber / your check, 35m · clean");
    assert_eq!(named("Maximilian Weber", 120), below);
}

/// Beside the name it would seem to be about the person, and what needs me comes first.
#[test]
fn nothing_stands_before_the_reason_that_needs_me() {
    assert_eq!(
        demo_card("PAY-129", 100),
        "! PAY-129 #91 3 pts / Token refresh / Lena · your review / not proven"
    );
    let long = with(demo_sprint(), "PAY-129", |story| Story {
        assignee: Some(person("Konstantin-Alexander")),
        ..story
    });
    assert_eq!(
        alone(long, "PAY-129", 100),
        "! PAY-129 #91 3 pts / Token refresh / Konstantin-Alexan… / your review, 2h / not proven"
    );
}

#[test]
fn both_numbers_stay_when_they_fit_with_less_space() {
    let buffer = |width| Ui::showing(demo_sprint(), (width, 30)).text();
    let (narrow, wide) = (buffer(100), buffer(160));
    assert!(narrow.contains("PAY-139  #85 2 pts"), "{narrow}");
    assert!(wide.contains("#85  2 pts"), "{wide}");
}

#[test]
fn a_very_long_key_or_name_is_cut() {
    let name = "LONG".repeat(30);
    let snapshot = Snapshot {
        columns: samples::columns(&[&name, "Done"]),
        ..sprint(&[], &[(&name, &name)])
    };
    for size in [SMALL, (100, 24), LARGE] {
        let ui = Ui::showing(snapshot.clone(), size);

        assert!(
            ui.card().is_some_and(|key| key.starts_with("LONG")),
            "{}",
            ui.text()
        );
        assert!(ui.shows("Title of"), "the title stays: {}", ui.text());
    }
}

#[test]
fn text_from_outside_is_cleaned() {
    let evil = "a\u{1b}[31mb\u{202e}c\nd";
    let snapshot = with(demo_sprint(), "PAY-155", |story| Story {
        title: evil.into(),
        assignee: Some(Person {
            id: "x".into(),
            name: evil.into(),
        }),
        ..story
    });
    let snapshot = Snapshot {
        columns: samples::columns(&["To Do", evil]),
        ..snapshot
    };
    let ui = Ui::showing(snapshot, LARGE);

    let text = ui.text();
    assert!(!text.contains(['\u{1b}', '\u{202e}']));
    assert_eq!(text.matches("a[31mbc d").count(), 3, "{text}");
}

#[test]
fn wide_characters_keep_the_columns_aligned() {
    let snapshot = with(demo_sprint(), "PAY-155", |story| Story {
        title: "請求書の顧客検索をキャッシュする 👩‍💻 そして速くする".into(),
        ..story
    });
    let ui = Ui::showing(snapshot, (100, 24));
    let buffer = ui.buffer();

    let (x, y) = find(&buffer, signs::CURSOR).expect("a card has the cursor");
    // The second column starts at the same place in every row of the card.
    let next = (x + 1..100).find(|x| buffer[(*x, y)].symbol() == "│");
    let next = next.expect("a card beside it");
    for row in y..y + 3 {
        assert_eq!(buffer[(next, row)].symbol(), "│", "{}", ui.text());
    }
}

/// As the chosen row of a list.
#[test]
fn the_card_under_the_cursor_is_bold_and_keeps_its_colors() {
    for theme in [Theme::new(true), Theme::new(false)] {
        let mut ui = Ui::showing(demo_sprint(), LARGE);
        ui.app = ui.app.with_theme(theme);
        ui.keys("l");
        let buffer = ui.buffer();
        let (x, y) = find(&buffer, signs::CURSOR).expect("a card has the cursor");

        let end = (x..buffer.area.width).find(|x| buffer[(*x, y)].symbol() == "│");
        let end = end.expect("a card beside it");
        let cells = (x..end).flat_map(|x| [&buffer[(x, y)], &buffer[(x, y + 1)]]);
        for cell in cells.filter(|cell| cell.symbol() != " ") {
            assert!(cell.modifier.contains(Modifier::BOLD), "{cell:?}");
            assert!(!cell.modifier.intersects(Modifier::REVERSED | Modifier::DIM));
        }
        let sign = &buffer[(x + 2, y)];
        let color = theme.warning().fg.unwrap_or(Color::Reset);
        assert_eq!((sign.symbol(), sign.fg), (signs::LOOK, color));
    }
}

#[test]
fn names_and_titles_are_not_pale() {
    let white = Colors {
        foreground: Some(Rgb(0, 0, 0)),
        background: Some(Rgb(255, 255, 255)),
        ..Colors::default()
    };
    let theme = Theme::new(true).fitted(&white, Depth::Full);
    let mut ui = Ui::showing(demo_sprint(), LARGE);
    ui.app = ui.app.with_theme(theme);
    let buffer = ui.buffer();
    let (x, y) = find(&buffer, "│").expect("a line between the columns");
    let is_dim = |x, y| Some(buffer[(x, y)].fg) == theme.dim().fg;

    assert_eq!(Some(buffer[(x, y)].fg), theme.line().fg, "the line");
    let heading = x + 3;
    assert_eq!(buffer[(heading, y)].symbol(), "I", "In Progress");
    assert!(!is_dim(heading, y));
    let key = x + 2 + SIGN_WIDTH;
    assert_eq!(buffer[(key, y + 2)].symbol(), "P", "{}", ui.text());
    assert!(!is_dim(key, y + 2), "the key");
    assert!(!is_dim(key, y + 3), "the title");
    assert!(is_dim(key + 30, y + 2), "the points");
}

/// Whose turn it is comes before how the work stands.
#[test]
fn the_sign_of_a_card_says_whose_turn_it_is() {
    let demo = demo_sprint;
    let session = |state: SessionState| Session {
        state,
        since: now(),
        ..demo().sessions[0].clone()
    };
    let with_session = |state| Snapshot {
        sessions: vec![session(state)],
        ..demo()
    };
    let name = session(SessionState::Working).story.0;
    for (state, sign) in [
        (SessionState::Working, "●"),
        (SessionState::Waiting(Why::asks("Which one?")), "?"),
        (SessionState::Stalled, "!"),
        (SessionState::Finished, "!"),
        (SessionState::Failed("no".into()), "✗"),
    ] {
        let card = alone(with_session(state.clone()), &name, 160);
        assert!(
            card.starts_with(&format!("{sign} PAY-")),
            "{state:?}: {card}"
        );
    }

    let idle = Snapshot {
        sessions: Vec::new(),
        ..demo()
    };
    let failed = alone(idle, "PAY-148", 160);
    assert!(failed.starts_with("✗ PAY-148"), "{failed}");
}

/// A name on it is that of somebody else.
#[test]
fn only_my_own_cards_have_no_name() {
    let of = |assignee: Option<Person>| {
        let snapshot = with(demo_sprint(), "PAY-155", |story| Story {
            assignee: assignee.clone(),
            ..story
        });
        alone(snapshot, "PAY-155", 160)
    };
    let namesake = Person {
        id: "another".into(),
        ..person("Alex")
    };
    let start = "○ PAY-155 3 pts / Cache customer lookup";

    assert_eq!(of(Some(person("Alex"))), format!("{start} / ready"));
    assert_eq!(of(Some(namesake)), format!("{start} / Alex"));
    assert_eq!(of(None), format!("{start} / nobody has it"));
}

#[test]
fn a_line_stands_between_the_columns_and_none_beside_the_cards() {
    for size in [SMALL, (100, 24), LARGE] {
        let ui = Ui::showing(demo_sprint(), size);
        let row = ui.lines().into_iter().find(|line| line.contains("PAY-155"));
        let row = row.expect("a card");
        let lines = if size == SMALL { 0 } else { 3 };
        assert_eq!(row.matches('│').count(), lines, "{}", ui.text());
        assert_eq!(ui.text().matches(signs::CURSOR).count(), 1, "{}", ui.text());
    }
}

#[test]
fn the_sign_of_a_card_counts_only_works_of_this_site() {
    let asks = WorkView {
        hold: Some(Hold::AskPush),
        ..work("PAY-139", Phase::Checking, 0)
    };
    let elsewhere = WorkView {
        account: Some(JiraAccount {
            site: "other.example.com".into(),
            email: String::new(),
            board: BoardId::Jira(1),
        }),
        ..asks.clone()
    };
    for (work, sign) in [(asks, "?"), (elsewhere, "!")] {
        let snapshot = Snapshot {
            works: Some(vec![work]),
            ..demo_sprint()
        };
        let card = alone(snapshot, "PAY-139", 160);
        assert!(card.starts_with(&format!("{sign} PAY-139")), "{card}");
    }
}

#[test]
fn the_sign_of_an_unsaved_card_says_if_it_needs_you() {
    let why = || "a reason".to_string();
    for (stage, sign) in [
        (UnsavedStage::Writing, "○"),
        (UnsavedStage::AiWrites("claude".into()), "●"),
        (UnsavedStage::Saving, "○"),
        (UnsavedStage::AiStopped(why()), "!"),
        (UnsavedStage::Unclear, "!"),
        (UnsavedStage::NotFound, "!"),
        (UnsavedStage::Refused(why()), "!"),
    ] {
        let unsaved = Unsaved {
            id: uuid::Uuid::from_u128(1),
            project: "PAY".into(),
            kind: "Story".into(),
            title: "Pay by card".into(),
            sprint: demo_sprint().sprints.first().map(|sprint| sprint.id),
            estimate: None,
            stage: stage.clone(),
            is_on_disk: true,
            sought_until: None,
        };
        let snapshot = Snapshot {
            unsaved: vec![unsaved],
            ..demo_sprint()
        };
        let ui = Ui::showing(snapshot, LARGE);
        assert!(
            ui.shows(&format!("{sign} not saved")),
            "{stage:?}\n{}",
            ui.text()
        );
    }
}

#[test]
fn a_change_that_jira_lacks_needs_you() {
    let demo = demo_sprint();
    let story = demo.stories.iter().find(|story| story.key.0 == "PAY-155");
    let story = story.expect("a story of the demo").clone();
    let snapshot = Snapshot {
        edits: vec![UnsavedEdit {
            story: story.id,
            key: story.key,
            title: story.title,
            stage: EditStage::Writing,
            is_on_disk: true,
        }],
        ..demo
    };
    let card = alone(snapshot, "PAY-155", 160);
    assert_eq!(
        card,
        "! PAY-155 3 pts / Cache customer lookup / change not saved"
    );
}

/// The demo card of this story as an issue of GitHub.
fn issue_card(name: &str, is_closed: bool) -> String {
    let snapshot = with(demo_sprint(), name, |story| Story {
        on_github: Some(Box::new(IssueParts {
            is_closed,
            ..IssueParts::default()
        })),
        ..story
    });
    alone(snapshot, name, 160)
}

#[test]
fn a_card_says_that_its_issue_is_closed_in_an_open_column() {
    assert_eq!(
        issue_card("PAY-155", true),
        "○ PAY-155 3 pts / Cache customer lookup / closed on GitHub"
    );
}

#[test]
fn a_closed_issue_in_the_last_column_needs_no_word_about_it() {
    assert_eq!(issue_card("PAY-130", true), demo_card("PAY-130", 160));
}

#[test]
fn the_card_of_an_open_issue_looks_as_before() {
    assert_eq!(issue_card("PAY-155", false), demo_card("PAY-155", 160));
}
