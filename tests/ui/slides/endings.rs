//! The sprint ends, or a day does, and the slides are still needed.

use crossterm::event::KeyCode;

use super::*;

/// Sprint 42 is over. `next` has begun, if there is one.
fn after_the_end(next: Option<u64>) -> Snapshot {
    let mut data = synced_later(real_snapshot());
    for sprint in &mut data.sprints {
        sprint.active = Some(sprint.id) == next;
    }
    // Its finished stories have left the board with it.
    data.stories.retain(|story| story.key.0 != "PAY-130");
    data
}

fn write_and_move(ui: &mut Ui) {
    go_to(ui, "OLD-1");
    write(ui, "Refund by mail", "Money comes back");
    ui.keys("J");
}

fn assert_own(ui: &Ui) {
    let order = [
        "1  PAY-130  Audit log endpoint",
        "2  OLD-1  Money comes back",
    ];
    assert_shows(ui, &order);
}

/// Many teams end a sprint just before they show it.
#[test]
fn the_slides_of_a_sprint_that_has_ended_are_still_there() {
    for (next, name) in [(Some(43), "Sprint 43"), (None, "The last 14 days")] {
        let mut ui = showing(material());
        write_and_move(&mut ui);
        receive(&mut ui, after_the_end(next));
        ui.command(":board");
        ui.command(":demo save demo.md");
        assert_shows(&ui, &["Open the slides first, with :demo."]);

        ui.command(":demo");
        assert_shows(
            &ui,
            &[
                "Which slides?",
                "1  Sprint 42 (has ended)",
                &format!("2  {name}"),
            ],
        );
        ui.click(&format!("2  {name}"));
        assert_ne!(answer(&mut ui, Ok(material())), sprint(42));
        assert_shows(&ui, &["1  OLD-1  Money comes back"]);
        ui.command(":demo");
        ui.click("(has ended)");
        assert_eq!(answer(&mut ui, Ok(material())), sprint(42));

        assert_own(&ui);
        let file = saved(&mut ui);
        assert_eq!(
            titles(&file.text)[1..3],
            ["Audit log endpoint", "Money comes back"]
        );
        ui.app.on_saved(file, Ok(SavedFile::Done));
        assert!(ui.command(":q").contains(&Effect::Quit));
    }
}

#[test]
fn nobody_is_asked_about_slides_that_never_were_there() {
    let mut ui = open(":board", real_snapshot());
    receive(&mut ui, after_the_end(Some(43)));
    ui.command(":demo");
    assert_eq!(answer(&mut ui, Ok(material())), sprint(43));

    ui.command(":demo");
    assert!(!ui.shows("Which slides?"), "{}", ui.text());
    // Those days were typed, and can be typed again.
    ui.command(":demo 2026-01-05");
    ui.command(":demo");
    assert!(!ui.shows("Which slides?"), "{}", ui.text());
}

/// Otherwise the list would grow with each sprint.
#[test]
fn an_older_sprint_is_only_offered_if_the_user_chose_something_for_it() {
    for is_own in [true, false] {
        let mut ui = showing(material());
        if is_own {
            write_and_move(&mut ui);
        }
        receive(&mut ui, after_the_end(Some(43)));
        ui.command(":demo");
        ui.click("2  Sprint 43");
        answer(&mut ui, Ok(material()));
        for looks_back in [false, true] {
            if looks_back {
                ui.key(ESC);
                ui.command(":demo");
                let name = if is_own { "Sprint 42" } else { "Sprint 43" };
                ui.click(&format!("{name} (has ended)"));
                answer(&mut ui, Ok(material()));
            }
            receive(&mut ui, after_the_end(None));
            ui.command(":demo");
            assert_shows(&ui, &["1  Sprint 43 (has ended)", "The last 14 days"]);
            assert_eq!(ui.shows("Sprint 42 (has ended)"), is_own, "{}", ui.text());
        }
    }
}

#[test]
fn another_login_forgets_the_old_sprints_too() {
    let mut ui = showing(material());
    receive(&mut ui, after_the_end(Some(43)));
    ui.command(":demo");
    let other = Snapshot {
        me: other_login().me,
        ..after_the_end(Some(43))
    };
    receive(&mut ui, other);
    assert!(!ui.shows("Which slides?"), "{}", ui.text());
    assert_eq!(answer(&mut ui, Ok(material())), sprint(43));

    let other = Snapshot {
        me: other_login().me,
        ..after_the_end(None)
    };
    receive(&mut ui, other);
    ui.command(":demo");
    assert_shows(&ui, &["1  Sprint 43 (has ended)", "2  The last 14 days"]);
}

#[test]
fn another_login_on_another_page_forgets_them_too() {
    let mut ui = showing(material());
    ui.command(":board");
    receive(&mut ui, after_the_end(Some(43)));
    let other = Snapshot {
        me: other_login().me,
        ..after_the_end(Some(43))
    };
    receive(&mut ui, other);
    ui.command(":demo");
    assert!(!ui.shows("Which slides?"), "{}", ui.text());
    assert_eq!(answer(&mut ui, Ok(material())), sprint(43));
}

/// The names come from Jira, and new data can come while the list is open.
#[test]
fn the_list_of_slides_is_safe_and_stays_as_it_is() {
    let odd = |mut data: Snapshot| {
        for sprint in &mut data.sprints {
            sprint.name = format!("Sprint\u{202e} {}", sprint.id);
        }
        data
    };
    let mut ui = in_folder(open(":demo", odd(real_snapshot())));
    answer(&mut ui, Ok(material()));
    receive(&mut ui, odd(after_the_end(Some(43))));
    ui.command(":backlog");
    go_to(&mut ui, "PAY-163");
    ui.command(":demo");
    assert_shows(&ui, &["1  Sprint 42 (has ended)", "2  Sprint 43"]);
    assert!(!ui.text().contains('\u{202e}'), "{}", ui.text());

    let mut newer = odd(after_the_end(Some(43)));
    newer.stories.retain(|story| story.key.0 != "PAY-163");
    receive(&mut ui, newer);
    ui.keys("1");
    assert_eq!(answer(&mut ui, Ok(material())), sprint(42));
}

/// Without sprints, `:demo` means other days after midnight.
#[test]
fn the_choice_for_the_last_days_goes_on_with_them() {
    let without = Snapshot {
        sprints: Vec::new(),
        ..real_snapshot()
    };
    for is_elsewhere in [false, true] {
        let mut ui = open(":demo", without.clone());
        let before = answer(&mut ui, Ok(material()));
        write_and_move(&mut ui);
        if is_elsewhere {
            ui.command(":demo 2026-01-05");
            answer(&mut ui, Ok(material()));
        }
        let tomorrow = now() + SignedDuration::from_hours(24);
        for key in ":demo".chars().map(KeyCode::Char).chain([ENTER]) {
            ui.buffer_at(tomorrow);
            ui.blind_key(key);
        }
        assert!(!ui.shows("Which slides?"), "{}", ui.text());

        assert_ne!(answer(&mut ui, Ok(material())), before);
        assert_own(&ui);
    }
}

/// Nobody may read "Next: Audit log endpoint" about something that is finished.
#[test]
fn what_was_read_before_the_end_can_lack_finished_stories() {
    let hint = "The sprint has ended since this was read. Read it again";
    let mut ui = showing(material());
    receive(&mut ui, synced_later(real_snapshot()));
    assert!(!ui.shows("has ended"), "{}", ui.text());
    let mut over = after_the_end(Some(43));
    receive(&mut ui, over.clone());
    assert_shows(&ui, &[hint]);

    // Later data doesn't move the end.
    let minutes = |minutes| Some(now() + SignedDuration::from_mins(minutes));
    over.synced_at = minutes(5);
    receive(&mut ui, over.clone());
    ui.keys("R");
    let (ask, at) = ui
        .looks_for(now() + SignedDuration::from_mins(2))
        .expect("a question");
    let content = Ok(Box::new(Content::Slides(Box::new(material()))));
    ui.app.on_message(ToUi::Look {
        ask,
        at,
        answer: content,
    });
    assert!(!ui.shows("has ended"), "{}", ui.text());
    over.synced_at = minutes(9);
    receive(&mut ui, over);
    assert!(!ui.shows("has ended"), "{}", ui.text());
}

const HAS_ENDED: &str = "The sprint has ended since this was read.";

fn minutes_later(minutes: i64, data: Snapshot) -> Snapshot {
    Snapshot {
        synced_at: Some(now() + SignedDuration::from_mins(minutes)),
        ..data
    }
}

/// A board that is too large to send comes without its sprints.
#[test]
fn a_sprint_that_was_only_left_out_has_not_ended() {
    let mut ui = showing(material());
    let without = Snapshot {
        sprints: Vec::new(),
        columns: Vec::new(),
        stories: Vec::new(),
        is_cut: true,
        ..real_snapshot()
    };
    receive(&mut ui, minutes_later(1, without));
    assert!(!ui.shows("has ended"), "{}", ui.text());
    receive(&mut ui, minutes_later(2, real_snapshot()));
    assert!(!ui.shows("has ended"), "{}", ui.text());
}

/// The words of an agent are often what is too long. The sprints are all there then.
#[test]
fn the_end_is_noticed_although_something_else_was_left_out() {
    let mut ui = showing(material());
    let over = Snapshot {
        is_cut: true,
        ..after_the_end(Some(43))
    };
    receive(&mut ui, over);
    assert_shows(&ui, &[HAS_ENDED]);
}

#[test]
fn the_end_is_noticed_if_no_sprint_is_left() {
    let mut ui = showing(material());
    let over = Snapshot {
        sprints: Vec::new(),
        ..after_the_end(None)
    };
    receive(&mut ui, over);
    assert_shows(&ui, &[HAS_ENDED]);
}

/// Jira can open a sprint again. When it ends then, more can be finished than was read.
#[test]
fn a_sprint_that_runs_again_can_end_once_more() {
    let mut ui = showing(material());
    receive(&mut ui, minutes_later(1, after_the_end(Some(43))));
    assert_shows(&ui, &[HAS_ENDED]);
    receive(&mut ui, minutes_later(2, real_snapshot()));
    assert!(!ui.shows("has ended"), "{}", ui.text());

    ui.keys("R");
    let read_at = now() + SignedDuration::from_mins(3);
    let (ask, at) = ui.looks_for(read_at).expect("a question");
    let answer = Ok(Box::new(Content::Slides(Box::new(material()))));
    ui.app.on_message(ToUi::Look { ask, at, answer });
    assert!(!ui.shows("has ended"), "{}", ui.text());
    receive(&mut ui, minutes_later(9, after_the_end(Some(43))));
    assert_shows(&ui, &[HAS_ENDED]);
}
