//! What a form never does: send by accident, offer what can't be sent, or hide the field with
//! the keys.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use cruisectl::domain::*;
use cruisectl::ui::app::Effect;
use jiff::SignedDuration;

use super::detail_support::*;
use super::form_rows::*;
use super::good_enough;
use super::reviewing;
use super::reviewing_team as team;
use super::support::*;
use super::{pull_requests, reviewing_team::DRAFT, reviewing_team::READY};

const EARLY: u64 = 100;

fn noting() -> Ui {
    let mut ui = reviewing::changes(snapshot());
    reviewing::form(&mut ui, "c", None);
    ui.keys("Fine");
    ui
}

fn commenting() -> Ui {
    let mut ui = reviewing::changes(snapshot());
    reviewing::form(&mut ui, "a", None);
    ui
}

/// All with a last row that sends them, filled in so that they can go out.
fn all_forms() -> Vec<(&'static str, Ui)> {
    vec![
        ("merge", merging(|_| {})),
        ("open", pull_requests::texts(|_| {})),
        ("review", commenting()),
        ("note", noting()),
        ("team", team::form_of(snapshot(), READY, team::goes)),
        ("leave", good_enough::form()),
    ]
}

fn press(ui: &mut Ui, key: KeyEvent) -> Vec<Effect> {
    ui.buffer();
    ui.app.on_key(key, now() + SignedDuration::from_secs(1))
}

/// Goes on until the keys are on the last row, before anything there can count.
#[track_caller]
fn goes_to_the_last_row(ui: &mut Ui) {
    for _ in 0..5 {
        if chosen(ui).iter().any(|row| row.contains(SEND_ROW)) {
            return;
        }
        assert_eq!(ui.key_after(EARLY, KeyCode::Tab), []);
    }
    panic!("no last row\n{}", ui.text());
}

fn has_send_row(ui: &Ui) -> bool {
    ui.shows(SEND_ROW)
}

/// Goes once through all places with `Tab`. Each of them has to be on the screen.
#[track_caller]
fn goes_round(ui: &mut Ui, places: usize) {
    for place in 0..places {
        assert_eq!(chosen(ui).len(), 1, "place {place}\n{}", ui.text());
        ui.key(KeyCode::Tab);
    }
}

#[test]
fn enter_is_held_back_on_the_last_row_until_it_was_seen() {
    for (name, mut ui) in all_forms() {
        goes_to_the_last_row(&mut ui);
        assert_eq!(ui.key_after(EARLY, ENTER), [], "{name}, too early");

        let held = KeyEvent::new_with_kind(ENTER, KeyModifiers::NONE, KeyEventKind::Repeat);
        assert_eq!(press(&mut ui, held), [], "{name}, held");
        assert_ne!(ui.key(ENTER), [], "{name}\n{}", ui.text());
    }
}

/// Some terminals tell them from a bare `Enter`, and there they mean a new line.
#[test]
fn enter_with_another_key_sends_nothing() {
    for (name, mut ui) in all_forms() {
        goes_to_the_last_row(&mut ui);
        for with in [
            KeyModifiers::SHIFT,
            KeyModifiers::ALT,
            KeyModifiers::CONTROL,
        ] {
            let effects = press(&mut ui, KeyEvent::new(ENTER, with));
            assert_eq!(effects, [], "{name}, {with:?}");
        }
        assert!(chosen(&ui)[0].contains(SEND_ROW), "{name}\n{}", ui.text());
    }
}

/// Whoever holds `Enter`, or presses it once too often, only wanted to get through the fields.
#[test]
fn enter_goes_through_the_fields_and_stops_before_the_last_row() {
    let mut ui = team::form_of(snapshot(), READY, team::goes);
    for press in 1..=6 {
        assert_eq!(ui.key(ENTER), [], "press {press}\n{}", ui.text());
    }
    assert!(chosen(&ui)[0].contains("Move to review"), "{}", ui.text());
    assert!(
        ui.shows("To send it, press Tab and then Enter."),
        "{}",
        ui.text()
    );
    ui.key(KeyCode::Tab);
    assert!(!ui.shows("To send it"), "{}", ui.text());
    assert_ne!(ui.key(ENTER), [], "{}", ui.text());

    // A merge that keeps the texts of the commits has only the choice.
    let mut ui = merging(|_| {});
    ui.click("Rebase");
    for press in 1..=3 {
        assert_eq!(ui.key(ENTER), [], "press {press}\n{}", ui.text());
    }
    assert!(ui.shows("To send it, press Tab"), "{}", ui.text());
}

/// It is a new line there, so there is nothing to say.
#[test]
fn enter_in_a_text_says_nothing() {
    let mut ui = merging(|_| {});
    ui.key(KeyCode::Tab);
    ui.key(KeyCode::Tab);
    ui.keys("One");
    ui.key(ENTER);
    assert!(!ui.shows("To send it"), "{}", ui.text());
    ui.keys("Two");
    assert_eq!(chosen(&ui), [" ❯ Two"]);
}

#[test]
fn down_goes_on_to_the_last_row() {
    let mut ui = team::form_of(snapshot(), READY, team::goes);
    for _ in 0..5 {
        assert_eq!(ui.key(KeyCode::Down), []);
    }
    assert!(chosen(&ui)[0].contains(SEND_ROW), "{}", ui.text());
}

#[test]
fn the_editor_is_offered_only_where_it_opens_something() {
    let mut ui = merging(|_| {});
    assert!(ui.shows("Ctrl+e Editor"), "{}", ui.text());
    ui.key(KeyCode::BackTab);
    assert!(!ui.shows("Ctrl+e Editor"), "{}", ui.text());
}

#[test]
fn many_reasons_leave_room_for_the_fields() {
    let long = "Integration tests (ubuntu-24.04, postgres 17, with the new export of invoices)";
    let named = Gap::RequiredMissing(long.into());
    for (gaps, count) in [(Gap::NotReadYet, 9), (named.clone(), 3), (named, 9)] {
        let mut ui = merging(|plan| {
            plan.merge = MergeState::Unknown(vec![gaps.clone(); count]);
            plan.clean = Cleanliness::Unknown(vec![gaps.clone(); count]);
            for way in &mut plan.ways {
                way.body = "Someone <a@example.com>\nmore\nmore\nmore".into();
            }
        });
        assert_eq!(ui.size, (80, 24));
        // Nothing that speaks against it goes without a word.
        for text in [
            "Nobody knows whether GitHub lets this be merged:",
            "Nobody knows whether it is clean:",
            "The text has an email address.",
        ] {
            assert!(ui.shows(text), "{text}\n{}", ui.text());
        }
        let is_told = ui.shows("more.") || ui.shows("A larger window shows more.");
        assert!(is_told, "{}", ui.text());
        goes_round(&mut ui, 4);
    }
}

/// There are no fields then, so nothing else needs the room.
#[test]
fn a_merge_that_is_blocked_shows_its_reasons() {
    let checks = |of: &str, count: usize| -> Vec<Gap> {
        let names = (1..=count).map(|at| format!("{of} {at}"));
        names.map(Gap::RequiredMissing).collect()
    };
    let ui = merging(|plan| {
        plan.merge = MergeState::Blocked {
            by: Vec::new(),
            gaps: checks("Test", 8),
        };
        plan.clean = Cleanliness::Unknown(checks("Lint", 3));
    });
    assert_eq!(ui.size, (80, 24));
    let names = (1..=8).map(|at| format!("Test {at}"));
    for name in names.chain((1..=3).map(|at| format!("Lint {at}"))) {
        assert!(ui.shows(&name), "{name}\n{}", ui.text());
    }
    assert!(ui.shows("The reasons are above."), "{}", ui.text());
}

/// The fields get only the rows that they need: a queue has none, and commits that keep their
/// texts have only the choice.
#[test]
fn without_a_text_to_write_all_reasons_are_there() {
    // These take two rows each.
    let long = " with the new export of invoices, on two versions of the database";
    let checks = |of: &str, rest: &str| -> Vec<Gap> {
        let names = (1..=3).map(|at| format!("{of} {at}{rest}"));
        names.map(Gap::RequiredMissing).collect()
    };
    for has_queue in [true, false] {
        let mut ui = merging(|plan| {
            plan.has_queue = has_queue;
            plan.merge = MergeState::Unknown(checks("Test", long));
            plan.clean = Cleanliness::Unknown(checks("Lint", ""));
        });
        if !has_queue {
            ui.click("Rebase");
        }
        assert_eq!(ui.size, (80, 24));
        for name in ["Test 1", "Test 2", "Test 3", "Lint 1", "Lint 2", "Lint 3"] {
            assert!(ui.shows(name), "{name}\n{}", ui.text());
        }
        assert!(has_send_row(&ui), "{}", ui.text());
        // Nothing has the keys at first if there is only the last row.
        if !has_queue {
            goes_round(&mut ui, 2);
        }
    }
}

/// The owners get a message too, so that is never left out without a sign.
#[test]
fn the_reasons_give_way_to_what_happens_to_others() {
    let names = |count: usize| ToTeam {
        owners: Owners {
            names: (1..=count).map(|at| format!("@shop/team-{at}")).collect(),
            unread: None,
        },
        ..ToTeam::default()
    };
    let form = |why: String, owners: usize| {
        let check = "Integration tests with the new export of invoices and all that goes with it";
        let data = with(|s| {
            let gaps = vec![Gap::RequiredMissing(check.into()); 3];
            pr_in(s, DRAFT).clean = Cleanliness::Unknown(gaps);
        });
        let stays = |trip: ReviewTrip| ToReview::Stays {
            key: trip.key,
            why: why.clone(),
        };
        let ui = team::form_of_team(data, DRAFT, stays, names(owners));
        assert_eq!(ui.size, (80, 24));
        for text in [
            "Nobody knows whether it is clean:",
            "About PAY-142: ",
            "Known here: ",
            "GitHub also asks the owners",
        ] {
            assert!(ui.shows(text), "{text}\n{}", ui.text());
        }
        ui
    };
    let ui = form("It stays.".into(), 9);
    assert!(ui.shows("@shop/team-9"), "{}", ui.text());
    assert!(!ui.shows("\u{2026}"), "{}", ui.text());

    for ui in [
        form("It stays.".into(), 90),
        form("a reason that matters ".repeat(60), 9),
    ] {
        assert!(ui.shows("\u{2026}"), "{}", ui.text());
    }
}

#[test]
fn in_a_larger_window_the_reasons_come_back() {
    let mut ui = merging(|plan| {
        plan.merge = MergeState::Unknown(vec![Gap::NotReadYet; 3]);
        plan.clean = Cleanliness::Unknown(vec![Gap::QueueUnknown; 3]);
        plan.ways
            .iter_mut()
            .for_each(|way| way.body = "Someone <a@example.com>".into());
    });
    ui.size = (80, 45);
    let count = |ui: &Ui, text: &str| ui.lines().iter().filter(|row| row.contains(text)).count();
    assert_eq!(
        count(&ui, "- Not read from GitHub yet."),
        3,
        "{}",
        ui.text()
    );
    assert_eq!(count(&ui, "- It's unknown whether"), 3, "{}", ui.text());
}

#[test]
fn many_notes_and_owners_leave_room_for_the_fields_too() {
    let notes = |from: u32| {
        (from..from + 9).map(|line| LineRemark {
            line,
            ..reviewing::note("Why?")
        })
    };
    let kept = ReviewDraft {
        lost: notes(100).collect(),
        ..reviewing::draft(notes(1).collect())
    };
    let mut ui = reviewing::changes(snapshot());
    reviewing::form(&mut ui, "a", Some(kept));
    ui.size = (80, 24);
    goes_round(&mut ui, 3);

    let data = with(|s| {
        let pr = pr_in(s, DRAFT);
        pr.clean = Cleanliness::Unknown(vec![Gap::RequiredMissing("long name ".repeat(9)); 9]);
    });
    let mut ui = team::form_of(data, DRAFT, team::goes);
    ui.size = (80, 24);
    assert!(
        ui.shows("Nobody knows whether it is clean:"),
        "{}",
        ui.text()
    );
    goes_round(&mut ui, 4);
}

/// Nothing the user can fill in helps then.
#[test]
fn what_can_not_be_sent_any_more_has_no_row_for_it() {
    let mut ui = pull_requests::texts(|_| {});
    goes_to_the_last_row(&mut ui);
    let at = now() + SignedDuration::from_secs(21);
    let (ask, at) = ui.looks_for(at).expect("a question");
    let mut content = look_in_demo(&at).expect("an answer");
    if let Content::NewPr(plan) = &mut content {
        plan.existing = Some(pr_id(12));
    }
    let answer = Ok(Box::new(content));
    ui.app
        .on_message(cruisectl::protocol::ToUi::Look { ask, at, answer });
    assert!(ui.shows("is open for this branch already."));
    assert!(
        !has_send_row(&ui) && !ui.shows("Ctrl+s Open"),
        "{}",
        ui.text()
    );
    // The keys went back into the text, and go round without a gap.
    ui.keys("Typed on");
    assert!(chosen(&ui)[0].contains("Typed on"), "{}", ui.text());
    assert!(
        !row_with(&ui, "Title ").contains("Typed on"),
        "{}",
        ui.text()
    );
    goes_round(&mut ui, 4);

    for key in ["a", "c"] {
        let old = ReviewDraft {
            head: Sha("0ld".into()),
            ..reviewing::draft(vec![reviewing::note("Why?")])
        };
        let mut ui = reviewing::changes(snapshot());
        reviewing::form_with_old(&mut ui, key, old, |changes| {
            changes.head = Sha("feedfeed".into());
        });
        assert!(
            ui.shows("New commits came since you looked."),
            "{key}\n{}",
            ui.text()
        );
        assert!(
            !has_send_row(&ui) && !ui.shows("Ctrl+s "),
            "{key}\n{}",
            ui.text()
        );
        goes_round(&mut ui, 2);
    }
}

#[test]
fn while_it_is_on_its_way_nothing_else_is_offered() {
    let forms = all_forms().into_iter();
    // A note and what is left go to the engine alone, and a story that moves closes the form.
    let to_engine = ["note", "leave", "team"];
    for (name, mut ui) in forms.filter(|(name, _)| !to_engine.contains(name)) {
        goes_to_the_last_row(&mut ui);
        assert!(is_deed(&ui.key(ENTER)), "{name}\n{}", ui.text());
        assert!(ui.shows("Waiting for GitHub."), "{name}\n{}", ui.text());
        assert!(!has_send_row(&ui), "{name}\n{}", ui.text());
        assert!(!ui.shows("Tab Next"), "{name}\n{}", ui.text());
    }
}

/// What belongs to the fields stands in their column.
#[test]
fn what_is_said_beside_the_fields_stands_in_their_column() {
    let ui = team::form_of(snapshot(), DRAFT, team::goes);
    let column = |ui: &Ui, text: &str| {
        let row = row_with(ui, text);
        row.len() - row.trim_start().len()
    };
    assert_eq!(column(&ui, " moves from "), 3, "{}", ui.text());
    assert_eq!(column(&ui, "Known here:"), 3, "{}", ui.text());

    let mut ui = reviewing::changes(snapshot());
    reviewing::form(
        &mut ui,
        "a",
        Some(reviewing::draft(vec![reviewing::note("Why?")])),
    );
    assert_eq!(column(&ui, "1 note on lines:"), 3, "{}", ui.text());
}
