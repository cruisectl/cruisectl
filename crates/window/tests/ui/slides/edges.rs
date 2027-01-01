//! What is easy to miss: other days, other stories and little room.

use crossterm::event::KeyCode;

use super::*;

fn open_story(name: &str, title: &str) -> DemoStory {
    DemoStory {
        state: StoryState::Open,
        ..done(name, title)
    }
}

#[test]
fn each_sprint_and_each_time_has_its_own_choice() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    ui.keys("v");

    ui.command(":demo 2026-01-05 2026-01-09");
    // Those of the sprint aren't what was asked for.
    assert_eq!(ui.command(":demo save demo.md"), []);
    assert_shows(&ui, &["The slides aren't here yet."]);
    answer(&mut ui, Ok(material()));
    assert_shows(&ui, &["1  OLD-1"]);

    ui.command(":demo");
    answer(&mut ui, Ok(material()));
    assert_shows(&ui, &["1  PAY-130"]);
}

#[test]
fn the_filter_stays_for_other_days() {
    let mut ui = showing(material());
    ui.keys("/audit");
    ui.key(ENTER);
    assert!(!ui.shows("OLD-1"), "{}", ui.text());

    ui.command(":demo 2026-01-05 2026-01-09");
    answer(&mut ui, Ok(material()));

    assert_shows(&ui, &["PAY-130"]);
    assert!(!ui.shows("OLD-1"), "{}", ui.text());
}

/// Whoever types the command again wants the newest, and is still where they were.
#[test]
fn the_same_command_again_keeps_the_place() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-2");
    ui.command(":demo");
    answer(&mut ui, Ok(material()));
    assert!(cursor_row(&ui).contains("OLD-2"), "{}", ui.text());

    // One question is enough.
    let mut ui = open(":demo", real_snapshot());
    ui.looks_for(now()).expect("a question");
    ui.command(":demo");
    assert_eq!(ui.looks_for(now()), None);
}

#[test]
fn new_data_of_the_board_leaves_the_days_that_were_typed() {
    let mut ui = showing(material());
    ui.command(":demo 2026-01-05");
    let of = answer(&mut ui, Ok(material()));
    receive(&mut ui, synced_later(real_snapshot()));
    ui.keys("R");
    assert_eq!(answer(&mut ui, Ok(material())), of);
}

#[test]
fn days_are_named_as_short_as_possible() {
    let unnamed = || DemoMaterial {
        title: " ".into(),
        ..material()
    };
    for (days, name) in [
        ("2026-01-05", " 5 January 2026 "),
        ("2026-01-05 2026-01-09", " 5 January to 9 January 2026 "),
        (
            "2025-12-29 2026-01-09",
            " 29 December 2025 to 9 January 2026 ",
        ),
    ] {
        let mut ui = open(&format!(":demo {days}"), real_snapshot());
        answer(&mut ui, Ok(unnamed()));
        assert!(ui.shows(&format!("\n{name}")), "{name}\n{}", ui.text());
    }
}

/// The text would be about a story of somebody else, with the same key.
#[test]
fn a_text_that_was_in_the_editor_at_another_login_is_gone() {
    let mut ui = showing(material());
    ui.command(":demo 2026-01-05");
    answer(&mut ui, Ok(material()));
    go_to(&mut ui, "OLD-1");
    let effects = ui.keys("e");
    let [Effect::EditText(text)] = &effects[..] else {
        panic!("{effects:?}")
    };

    receive(&mut ui, other_login());
    // The days were those of the other one, too.
    assert_eq!(answer(&mut ui, Ok(material())), sprint(42));
    assert_shows(&ui, &["OLD-1    Refund by mail"]);
    ui.app.on_edited_text(Edited {
        text: Some(text.replace("Refund by mail", "Money comes back")),
        ..Edited::default()
    });

    assert!(!ui.shows("Money comes back"), "{}", ui.text());
}

#[test]
fn a_slide_moves_past_those_that_are_hidden() {
    let mut ui = showing(material());
    // From now on this is the choice of the user.
    go_to(&mut ui, "OLD-1");
    ui.keys("JK");
    receive(&mut ui, opened_again("PAY-130"));
    assert_shows(&ui, &["1  OLD-1", "2  OLD-2"]);

    go_to(&mut ui, "OLD-2");
    ui.keys("K");

    assert_shows(&ui, &["1  OLD-2", "2  OLD-1"]);
}

/// Nobody has chosen it, but it was there a moment ago.
#[test]
fn a_suggested_story_that_was_opened_again_is_named_too() {
    let mut ui = showing(material());
    assert_shows(&ui, &["2  PAY-130"]);
    receive(&mut ui, opened_again("PAY-130"));
    assert_shows(&ui, &["Chosen, but not counted as finished now PAY-130"]);
}

#[test]
fn what_was_read_stays_if_it_can_not_be_read_again() {
    let mut ui = showing(material());
    ui.keys("R");
    assert_shows(&ui, &["Reading the stories again."]);
    ui.looks_for(now()).expect("a question");
    ui.keys("R");
    assert_shows(&ui, &["The stories are on their way already."]);

    let mut ui = showing(material());
    ui.keys("R");
    answer(&mut ui, Err("Jira is down."));
    assert_shows(&ui, &["Jira is down.", "1  OLD-1"]);

    ui.app.on_disconnect();
    ui.keys("R");
    assert!(!ui.shows("Reading the stories again."), "{}", ui.text());
}

#[test]
fn the_list_keeps_room_below_a_long_reason() {
    let mut ui = showing(material());
    ui.keys("R");
    answer(&mut ui, Err(&"Jira is down. ".repeat(200)));
    go_to(&mut ui, "OLD-1");
}

#[test]
fn a_story_that_is_not_on_the_board_has_only_its_page() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    ui.key(ENTER);
    assert_shows(&ui, &["OLD-1 isn't on the board. Press o for its page."]);
    let app = std::mem::replace(&mut ui.app, App::new(KeyMap::default()));
    ui.app = app.with_site(Some("shop.atlassian.net".into()));
    let link = format!("{JIRA}/OLD-1");
    assert_eq!(ui.keys("o"), [Effect::Browse(link)]);
}

/// Their commands would be about something that nobody sees.
#[test]
fn slides_below_a_story_are_not_saved() {
    let mut ui = showing(material());
    go_to(&mut ui, "PAY-130");
    ui.key(ENTER);
    assert_shows(&ui, &["Overview"]);
    assert_eq!(ui.command(":demo save demo.md"), []);
    assert_shows(&ui, &["Open the slides first, with :demo."]);
}

#[test]
fn without_slides_nobody_is_offered_to_copy_them() {
    let mut ui = showing(material());
    assert!(ui.shows("Slides"));
    ui.size = (170, 40);
    assert!(ui.shows("Copy slides"), "{}", ui.text());
    for _ in 0..3 {
        go_to(&mut ui, "1  ");
        ui.keys("v");
    }
    assert!(!ui.shows("Copy slides"), "{}", ui.text());
}

#[test]
fn a_file_is_only_replaced_after_a_yes() {
    let mut without = material();
    without.stories[0].by_agent = false;
    let mut ui = showing(without.clone());
    let file = written(&ui.command(":demo save demo.md"));
    assert!(!file.replaces);
    ui.app.on_saved(file, Ok(SavedFile::Done));
    let shown = ui.text();
    assert!(!shown.contains("Without a slide, because"), "{shown}");

    // Nobody has to choose between two that are the same.
    ui.command(":demo save");
    assert_shows(&ui, &["1  demo-sprint-42.md"]);
    assert!(!ui.shows("agents)"), "{}", ui.text());
    ui.key(ESC);

    // A gap about agents is a word about them.
    without.unread = vec![Unread {
        what: Missing::WhoDidIt,
        place: None,
        why: "The log is damaged.".into(),
    }];
    let mut ui = showing(without);
    assert_eq!(ui.command(":demo save demo.md"), []);
    assert_shows(&ui, &["Save as /home/alex/work/demo.md"]);
}

#[test]
fn many_texts_and_a_long_title_are_cut() {
    let mut many = material();
    many.title = "The sprint in which everything gets better for all of us".into();
    many.stories = (1..6)
        .map(|x| done(&format!("OLD-{x}"), "Refund"))
        .collect();
    let mut ui = showing(many);
    for number in 1..6 {
        go_to(&mut ui, &format!("OLD-{number}"));
        if number > 3 {
            ui.keys("v");
            go_to(&mut ui, &format!("OLD-{number}"));
        }
        write(&mut ui, "Refund", &format!("Better {number}"));
    }
    ui.command(":demo save");
    assert_shows(&ui, &["demo-the-sprint-in-which-everything-gets.md"]);
    ui.key(ESC);

    assert_eq!(ui.command(":q"), []);
    let said = "Your texts for OLD-1, OLD-2 and 3 others are in no file";
    assert_shows(&ui, &[said]);
}

#[test]
fn the_same_gap_and_the_same_key_twice_are_no_problem() {
    let mut twice = with_gaps();
    twice.unread.extend(twice.unread.clone());
    twice.stories.push(open_story("PAY-142", "Another one"));
    let mut ui = showing(twice);
    ui.size = (120, 45);
    assert_eq!(ui.text().matches("The log is damaged.").count(), 1);

    // The cursor gets past the first one.
    go_to(&mut ui, "Another one");
}

/// Nobody can choose between two entries that look the same.
#[test]
fn both_choices_about_agents_can_be_told_apart_at_every_width() {
    let folder = "~/Documents/projects/shop/billing/sprint-reviews/2026/december";
    let long = "sprint-42-with-a-very-long-name-that-nobody-can-read-in-one-look.md";
    for (name, end) in [
        (format!("{folder}/demo.md"), "/2026/december/demo.md"),
        (format!("{folder}/{long}"), "nobody-can-read-in-one-look.md"),
    ] {
        for columns in [80, 120] {
            let mut ui = showing(material());
            ui.size = (columns, 24);
            assert_eq!(ui.command(&format!(":demo save {name}")), []);
            for text in [
                "Save as ...",
                end,
                "Say where agents worked",
                "Without agents",
            ] {
                assert!(ui.shows(text), "{text:?} at {columns}\n{}", ui.text());
            }
        }
    }
}

/// While the list was open, the stories came again.
#[test]
fn an_agent_that_becomes_known_is_asked_about() {
    let mut without = material();
    without.stories[0].by_agent = false;
    let mut ui = showing(without);
    ui.keys("R");
    ui.command(":demo save");
    answer(&mut ui, Ok(material()));

    assert_eq!(ui.click("demo-sprint-42.md"), []);
    let file = written(&ui.click("Without agents"));

    assert!(file.path.ends_with("demo-sprint-42.md"));
    assert!(!file.text.contains("agent"), "{}", file.text);
}

/// On the board it can have a status without a column, or be in another sprint.
#[test]
fn a_chosen_story_that_doesnt_count_says_why_and_only_once() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");
    ui.keys("R");
    let mut newer = material();
    for story in &mut newer.stories {
        match &*story.story.key.0 {
            "OLD-1" => story.state = StoryState::Unknown,
            "PAY-130" => story.state = StoryState::Open,
            _ => {}
        }
    }
    newer.stories.retain(|story| story.story.key.0 != "OLD-2");
    answer(&mut ui, Ok(newer));

    let shows = [
        "Chosen, but not counted as finished now",
        "your text, the top of the list says why",
        "PAY-130  Audit log endpoint  not finished",
        "not among the stories any more",
    ];
    assert_shows(&ui, &shows);
    for key in ["OLD-1", "OLD-2", "PAY-130"] {
        assert_eq!(ui.places_of(key).len(), 1, "{key}\n{}", ui.text());
    }
    // The others still stand in their part.
    assert_shows(&ui, &["Comes next", "PAY-142"]);
    go_to(&mut ui, "OLD-1");
    ui.keys("e");
    assert_shows(&ui, &["OLD-1 doesn't count as finished now"]);

    go_to(&mut ui, "OLD-3");
    ui.keys("v");
    ui.size = (300, 24);
    let file = written(&ui.command(":demo save demo.md"));
    ui.app.on_saved(file, Ok(SavedFile::Done));
    let said = "because they don't count as finished now: OLD-1, PAY-130 and OLD-2.";
    assert_shows(&ui, &[said]);
}

#[test]
fn a_slide_without_a_title_has_that_of_the_file() {
    for (text, title) in [
        ("\n", "OLD-1"),
        ("\n\n  Money comes back\n", "Money comes back"),
    ] {
        let mut ui = showing(material());
        go_to(&mut ui, "OLD-1");
        ui.keys("e");
        ui.app.on_edited_text(Edited {
            text: Some(text.into()),
            ..Edited::default()
        });
        assert_shows(&ui, &[&format!("1  OLD-1  {title}  your text")]);
        let file = saved(&mut ui);
        assert_eq!(titles(&file.text)[1], title);
    }
}

/// The board and its stories are the same as before.
#[test]
fn another_login_on_github_keeps_the_choice_and_the_texts() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");
    ui.keys("J");
    go_to(&mut ui, "OLD-2");
    let effects = ui.keys("e");
    let [Effect::EditText(text)] = &effects[..] else {
        panic!("{effects:?}")
    };

    let mut other = real_snapshot();
    other.github_me.as_mut().expect("a login").id = "U_somebody".into();
    receive(&mut ui, other);
    // The pull requests were those that the other one may see.
    ui.blind_key(KeyCode::Char('y'));
    assert!(!ui.shows("Copy the slides"), "{}", ui.text());
    assert!(!ui.shows("OLD-1"), "{}", ui.text());
    ui.app.on_edited_text(Edited {
        text: Some(text.replace("Tidy the logs", "Quiet logs")),
        ..Edited::default()
    });
    assert_eq!(answer(&mut ui, Ok(material())), sprint(42));

    let order = [
        "1  PAY-130  Audit log endpoint",
        "2  OLD-1  Money comes back",
        "3  OLD-2  Quiet logs",
    ];
    assert_shows(&ui, &order);
}
