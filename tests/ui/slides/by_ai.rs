//! What an AI writes on the slides, and what stays with the user.

use cruisectl::domain::slides::{SlideText, SlidesByAi};
use cruisectl::domain::{AiRequest, AiTarget, StoryAnswer, StoryKey, StoryRequest};
use uuid::Uuid;

use super::super::new_story_support::{answer as reply, asked};
use super::*;

const COMMAND: &str = ":demo text";
const QUESTION: &str = "May Claude Code write the slides of your demos?";
/// In the order of their slides. `OLD-3` is finished too, but has none.
const ALL: [&str; 3] = ["OLD-1", "PAY-130", "OLD-2"];

struct Wanted {
    /// The number of the question.
    ask: u64,
    id: Uuid,
    goal: Option<String>,
    stories: Vec<StoryKey>,
}

#[track_caller]
fn wanted(effects: &[Effect]) -> Wanted {
    let (ask, request) = asked(effects);
    match request {
        StoryRequest::Ai(AiRequest::Slides {
            id,
            goal,
            stories,
            agreed: None,
        }) => Wanted {
            ask,
            id,
            goal,
            stories,
        },
        other => panic!("slides, not {other:?}"),
    }
}

fn names(wanted: &Wanted) -> Vec<&str> {
    wanted.stories.iter().map(|key| &*key.0).collect()
}

/// `(story, what is better)`
fn by_ai(texts: &[(&str, &str)], left_out: &[&str]) -> StoryAnswer {
    let texts = texts.iter().map(|(name, better)| SlideText {
        key: story_key(name),
        better: (*better).into(),
        for_whom: "Support".into(),
        show: "Open the mail".into(),
    });
    StoryAnswer::Slides(SlidesByAi {
        by: "Claude Code".into(),
        texts: texts.collect(),
        left_out: left_out.iter().map(|name| story_key(name)).collect(),
    })
}

/// The slides that are suggested for these stories, with one text of an AI.
fn written_by_ai() -> Ui {
    let mut ui = showing(material());
    let ask = wanted(&ui.command(COMMAND)).ask;
    reply(
        &mut ui,
        ask,
        by_ai(&[("OLD-1", "Refunds send a mail")], &[]),
    );
    ui
}

#[test]
fn an_ai_gets_the_goal_and_the_stories_with_a_slide() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-2");
    ui.keys("v");

    let wanted = wanted(&ui.command(COMMAND));

    let expected: Vec<_> = ALL.into_iter().filter(|name| *name != "OLD-2").collect();
    assert_eq!(names(&wanted), expected);
    assert_eq!(
        wanted.goal.as_deref(),
        Some("Exports customers can rely on")
    );
    assert_shows(
        &ui,
        &["The AI writes the slides. Type :demo text again to stop it."],
    );
    ui.command(":board");
    assert_shows(&ui, &["AI writes slides"]);
}

#[test]
fn no_story_goes_to_an_ai_before_a_yes() {
    let mut ui = showing(material());
    let first = wanted(&ui.command(COMMAND));
    let target = AiTarget {
        program: "claude".into(),
        provider: None,
        services: Vec::new(),
        secrets: Vec::new(),
    };
    let question = StoryAnswer::NeedsAiConsent {
        question: QUESTION.into(),
        target: Box::new(target.clone()),
        unsaved: Vec::new(),
    };
    reply(&mut ui, first.ask, question);
    assert_shows(&ui, &[QUESTION]);

    let (ask, request) = asked(&ui.keys("y"));

    let expected = AiRequest::Slides {
        id: first.id,
        goal: first.goal,
        stories: first.stories,
        agreed: Some(target),
    };
    assert_eq!(request, StoryRequest::Ai(expected));
    // The answer after the yes counts too.
    reply(
        &mut ui,
        ask,
        by_ai(&[("OLD-1", "Refunds send a mail")], &[]),
    );
    assert_shows(&ui, &["Refunds send a mail"]);
}

#[test]
fn the_same_command_stops_the_writing() {
    let mut ui = showing(material());
    let first = wanted(&ui.command(COMMAND));

    let (_, request) = asked(&ui.command(COMMAND));

    assert_eq!(request, StoryRequest::Ai(AiRequest::Stop { id: first.id }));
    let stopped = StoryAnswer::Failed("You stopped the AI.".into());
    reply(&mut ui, first.ask, stopped);
    assert_shows(&ui, &["You stopped the AI.", "Refund by mail"]);
    wanted(&ui.command(COMMAND));
}

#[test]
fn a_story_it_left_out_keeps_its_text() {
    let mut ui = showing(material());
    let ask = wanted(&ui.command(COMMAND)).ask;

    let texts = [("OLD-1", "Refunds send a mail")];
    reply(&mut ui, ask, by_ai(&texts, &["PAY-130", "OLD-2"]));

    let slides = [
        "PAY-130  Audit log endpoint",
        "OLD-1  Refunds send a mail  text by an AI",
        "OLD-2  Tidy the logs",
        "Claude Code wrote the text for OLD-1. Read it first: e opens a slide.",
        "It wrote nothing of use for PAY-130 and OLD-2, so nothing changed there.",
    ];
    ui.size = (120, 30);
    assert_shows(&ui, &slides);
    insta::assert_snapshot!("slides_by_ai_120x30", ui.text());
    let file = saved(&mut ui).text;
    assert!(file.contains("Refunds send a mail"), "{file}");
    assert!(file.contains("Open the mail"), "{file}");
    // What comes from us stays.
    assert!(
        file.contains("A mail says that the money is back"),
        "{file}"
    );
    assert!(file.contains(JIRA), "{file}");
}

#[test]
fn a_text_of_the_user_is_not_replaced() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");

    assert_eq!(ui.command(COMMAND), []);
    assert_shows(
        &ui,
        &[
            "Which slides may an AI write?",
            "Only those without my own text",
            "All, and replace my text for OLD-1",
        ],
    );
    let others = wanted(&ui.click("Only those without my own text"));
    assert_eq!(names(&others), ["PAY-130", "OLD-2"]);
    let texts = [("OLD-1", "Something else"), ("OLD-2", "The logs are quiet")];
    reply(&mut ui, others.ask, by_ai(&texts, &[]));
    assert_shows(&ui, &["Money comes back  your text", "The logs are quiet"]);

    // It is there to be replaced if the user says so.
    ui.command(COMMAND);
    let all = wanted(&ui.click("All, and replace my text"));
    assert_eq!(names(&all), ALL);
    reply(
        &mut ui,
        all.ask,
        by_ai(&[("OLD-1", "Refunds send a mail")], &[]),
    );
    assert_shows(&ui, &["Refunds send a mail  text by an AI"]);
}

#[test]
fn nothing_is_sent_if_the_user_closes_the_question() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");
    ui.command(COMMAND);
    assert_eq!(ui.key(ESC), []);
    assert_shows(&ui, &["Money comes back  your text"]);
    assert!(!ui.shows("The AI writes"), "{}", ui.text());
}

#[test]
fn there_is_only_one_answer_if_all_slides_are_the_users() {
    let mut ui = showing(material());
    for name in ["PAY-130", "OLD-2"] {
        go_to(&mut ui, name);
        ui.keys("v");
    }
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");

    ui.command(COMMAND);

    assert_shows(&ui, &["All, and replace my text for OLD-1"]);
    assert!(!ui.shows("Only those"), "{}", ui.text());
}

/// A text that nobody sees now can't be lost by it.
#[test]
fn a_text_without_a_slide_asks_nothing() {
    let mut ui = showing(material());
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");
    ui.keys("v");
    assert_eq!(names(&wanted(&ui.command(COMMAND))), ["PAY-130", "OLD-2"]);
}

#[test]
fn what_the_user_writes_meanwhile_stays() {
    let mut ui = showing(material());
    let ask = wanted(&ui.command(COMMAND)).ask;
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "Refund by mail", "Money comes back");

    let texts = [
        ("OLD-1", "Refunds send a mail"),
        ("OLD-2", "The logs are quiet"),
    ];
    reply(&mut ui, ask, by_ai(&texts, &[]));

    ui.size = (120, 30);
    let shown = [
        "Money comes back  your text",
        "The logs are quiet  text by an AI",
        "You have changed OLD-1 meanwhile, so your text stays.",
    ];
    assert_shows(&ui, &shown);
}

/// The answer came while the editor was open, and the user has changed nothing there.
#[test]
fn an_editor_without_a_change_does_not_undo_a_text() {
    let mut ui = showing(material());
    let ask = wanted(&ui.command(COMMAND)).ask;
    go_to(&mut ui, "OLD-1");
    let effects = ui.keys("e");
    let [Effect::EditText(text)] = &effects[..] else {
        panic!("{effects:?}")
    };
    reply(
        &mut ui,
        ask,
        by_ai(&[("OLD-1", "Refunds send a mail")], &[]),
    );

    ui.app.on_edited_text(Edited {
        text: Some(text.clone()),
        ..Edited::default()
    });

    assert_shows(&ui, &["Refunds send a mail  text by an AI"]);
}

#[test]
fn a_text_of_an_ai_is_written_anew_without_a_question() {
    let mut ui = written_by_ai();
    let again = wanted(&ui.command(COMMAND));
    assert_eq!(names(&again), ALL);
    reply(
        &mut ui,
        again.ask,
        by_ai(&[("OLD-1", "A mail tells of refunds")], &[]),
    );
    assert_shows(&ui, &["A mail tells of refunds  text by an AI"]);

    // From now on it is the user's.
    go_to(&mut ui, "OLD-1");
    write(&mut ui, "A mail tells", "Your mail tells");
    assert_shows(&ui, &["Your mail tells of refunds  your text"]);
    assert_eq!(ui.command(COMMAND), []);
}

#[test]
fn a_text_that_was_paid_for_is_not_lost_with_the_window() {
    let mut ui = written_by_ai();
    assert_eq!(ui.command(":q"), []);
    assert_shows(&ui, &["Your text for OLD-1 is in no file yet."]);
}

#[test]
fn texts_that_come_while_the_user_is_elsewhere_are_told() {
    let mut ui = showing(material());
    let ask = wanted(&ui.command(COMMAND)).ask;
    ui.command(":board");
    reply(
        &mut ui,
        ask,
        by_ai(&[("OLD-1", "Refunds send a mail")], &[]),
    );
    assert_shows(&ui, &["Claude Code wrote the text for OLD-1."]);
    ui.click("Claude Code wrote");
    assert_shows(&ui, &["Refunds send a mail"]);
}

/// Somebody else can have stories with the same keys.
#[test]
fn texts_for_somebody_elses_slides_are_dropped() {
    let mut ui = showing(material());
    let ask = wanted(&ui.command(COMMAND)).ask;
    receive(&mut ui, other_login());
    answer(&mut ui, Ok(material()));

    reply(
        &mut ui,
        ask,
        by_ai(&[("OLD-1", "Refunds send a mail")], &[]),
    );

    let shown = ["OLD-1  Refund by mail", "the texts of the slides are gone"];
    assert_shows(&ui, &shown);
}

/// The last days begin and end one day later each day, also while the AI writes.
#[test]
fn a_text_for_the_last_days_keeps_its_slides_the_next_day() {
    let without = Snapshot {
        sprints: Vec::new(),
        ..real_snapshot()
    };
    let mut ui = open(":demo", without);
    answer(&mut ui, Ok(material()));
    let ask = wanted(&ui.command(COMMAND)).ask;
    let tomorrow = now() + SignedDuration::from_hours(24);
    for key in ":demo".chars().map(KeyCode::Char).chain([ENTER]) {
        ui.buffer_at(tomorrow);
        ui.blind_key(key);
    }

    reply(
        &mut ui,
        ask,
        by_ai(&[("OLD-1", "Refunds send a mail")], &[]),
    );

    // The slides stay as they are for the text, whatever is suggested now.
    let mut newer = material();
    newer.stories.retain(|story| story.story.key.0 != "OLD-2");
    newer.stories.reverse();
    answer(&mut ui, Ok(newer));
    let order = [
        "1  OLD-1  Refunds send a mail",
        "2  PAY-130  Audit log endpoint",
    ];
    assert_shows(&ui, &order);
    assert!(!ui.shows("3  OLD-3"), "{}", ui.text());
}

#[test]
fn without_slides_the_command_says_what_to_do() {
    let mut ui = open(":board", real_snapshot());
    assert_eq!(ui.command(COMMAND), []);
    assert_shows(&ui, &["Open the slides first, with :demo."]);

    let mut ui = showing(material());
    for name in ALL {
        go_to(&mut ui, name);
        ui.keys("v");
    }
    assert_eq!(ui.command(COMMAND), []);
    assert_shows(&ui, &["Pick a story first"]);
}

/// The slides are read again while the AI writes, and once more after it.
#[test]
fn criteria_beside_a_text_of_an_ai_are_the_newest() {
    let with = |criterion: &str| {
        let mut material = material();
        let mut stories = material.stories.iter_mut();
        let story = stories.find(|story| story.story.key.0 == "OLD-1");
        story.expect("the story").criteria = vec![criterion.into()];
        material
    };
    let mut ui = showing(with("First"));
    let ask = wanted(&ui.command(COMMAND)).ask;
    ui.command(":demo");
    answer(&mut ui, Ok(with("Second")));
    let sentence = "Customers can now see every refund in their account without calling support or \
                    writing a mail.";
    reply(&mut ui, ask, by_ai(&[("OLD-1", sentence)], &[]));

    let file = saved(&mut ui).text;
    assert!(file.contains("- Second"), "{file}");
    // A long sentence is whole, below the title that the slide had.
    let whole = format!("# Refund by mail\n\n{sentence}\n\nFor Support");
    assert!(file.contains(&whole), "{file}");

    ui.command(":demo");
    answer(&mut ui, Ok(with("Third")));
    let file = saved(&mut ui).text;
    assert!(
        file.contains("- Third") && !file.contains("Second"),
        "{file}"
    );
    assert!(file.contains(sentence), "{file}");
}
