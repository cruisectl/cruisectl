use super::*;

fn picked(material: &Material) -> Vec<(String, Reason)> {
    let picks = suggest(material).picks.into_iter();
    picks.map(|pick| (pick.key.0, pick.reason)).collect()
}

fn with_goal(goal: &str, stories: Vec<Candidate>) -> Material {
    Material {
        goal: Some(goal.into()),
        ..material(stories)
    }
}

/// The reason of the first story, which has two others beside it.
fn reason_of(goal: &str, story: Candidate) -> Option<Reason> {
    let key = story.story.key.clone();
    let others = [done("X-8", "Alpha"), done("X-9", "Beta")];
    let stories = [story].into_iter().chain(others).collect();
    let picks = suggest(&with_goal(goal, stories)).picks;
    let pick = picks.into_iter().find(|pick| pick.key == key);
    pick.map(|pick| pick.reason)
}

fn of_kind(kind: &str, candidate: Candidate) -> Candidate {
    Candidate {
        kind: kind.into(),
        ..candidate
    }
}

fn sized(key: &str, points: f32) -> Candidate {
    Candidate {
        points: Some(points),
        ..done(key, key)
    }
}

fn large(points: &[f32]) -> usize {
    let stories = points.iter().enumerate();
    let stories = stories.map(|(at, points)| sized(&format!("X-{at}"), *points));
    let picked = picked(&material(stories.collect()));
    let is_large = |(_, reason): &&(String, Reason)| *reason == Reason::Large;
    picked.iter().filter(is_large).count()
}

#[test]
fn an_open_story_is_never_picked() {
    let stories = vec![
        of_kind("Story", open("PAY-1", "Pay by card")),
        done("PAY-2", "Pay by bill"),
    ];
    let picked = picked(&with_goal("PAY-1 and pay by card", stories));
    assert_eq!(picked.len(), 1);
    assert_eq!(picked[0].0, "PAY-2");
}

#[test]
fn a_story_whose_state_is_unknown_is_not_done() {
    let suggestion = suggest(&material(vec![unknown("PAY-1", "Pay by card")]));
    assert_eq!(suggestion.picks, Vec::new());
    let note = suggestion.note.expect("a note");
    assert_eq!(
        note,
        "No finished story was found. Whether 1 more is finished isn't known."
    );
}

#[test]
fn the_reasons_have_an_order_and_then_the_rank_decides() {
    let stories = vec![
        done("PAY-1", "Tidy up"),
        sized("PAY-2", 13.0),
        of_kind("Story", done("PAY-3", "See old bills")),
        of_kind("Story", done("PAY-4", "Print a bill")),
        done("PAY-5", "Pay by credit card"),
        open("PAY-6", "Later"),
        Candidate {
            points: Some(1.0),
            ..open("PAY-7", "Later too")
        },
        Candidate {
            points: Some(1.0),
            ..open("PAY-8", "Much later")
        },
    ];
    let picked = picked(&with_goal("Customers pay by card", stories));
    let picked: Vec<_> = picked.iter().map(|(key, why)| (&key[..], *why)).collect();
    let expected = [
        ("PAY-5", Reason::ServesGoal),
        ("PAY-3", Reason::UsersNotice),
        ("PAY-4", Reason::UsersNotice),
        ("PAY-2", Reason::Large),
    ];
    assert_eq!(picked, expected);
}

#[test]
fn at_most_five_are_picked() {
    let story = |at| of_kind("Story", done(&format!("PAY-{at}"), "Something"));
    let suggestion = suggest(&material((1..=9).map(story).collect()));
    let keys: Vec<_> = suggestion.picks.iter().map(|pick| &pick.key.0).collect();
    assert_eq!(keys, ["PAY-1", "PAY-2", "PAY-3", "PAY-4", "PAY-5"]);
    assert_eq!(suggestion.note, None);
}

#[test]
fn without_a_goal_there_are_still_three_picks_with_a_reason() {
    let story = |at| done(&format!("PAY-{at}"), "Something");
    let picked = picked(&material((1..=9).map(story).collect()));
    let expected = ["PAY-1", "PAY-2", "PAY-3"].map(|key| (key.to_string(), Reason::LittleElse));
    assert_eq!(picked, expected);
}

#[test]
fn two_finished_stories_are_both_taken() {
    let stories = vec![
        done("PAY-1", "Tidy up"),
        of_kind("Story", done("PAY-2", "Print a bill")),
        open("PAY-3", "Later"),
    ];
    let suggestion = suggest(&material(stories));
    assert_eq!(suggestion.picks.len(), 2);
    assert_eq!(
        suggestion.note.as_deref(),
        Some("Only 2 stories are finished.")
    );

    let one = suggest(&material(vec![done("PAY-1", "Tidy up")]));
    assert_eq!(one.note.as_deref(), Some("Only 1 story is finished."));
}

#[test]
fn a_sprint_without_finished_stories_says_so() {
    let none = suggest(&material(vec![open("PAY-1", "Pay by card")]));
    assert_eq!(none.picks, Vec::new());
    assert_eq!(none.note.as_deref(), Some("No story is finished yet."));
}

#[test]
fn stories_that_could_not_be_read_are_not_taken_for_none() {
    let mut material = material(Vec::new());
    material.unread = vec![unread_stories()];
    let note = suggest(&material).note.expect("a note");
    assert_eq!(
        note,
        "No finished story was found. Not all stories could be read."
    );
    // With enough of them, it is still said.
    let story = |at| done(&format!("PAY-{at}"), "Something");
    material.stories = (1..=4).map(story).collect();
    let note = suggest(&material).note;
    assert_eq!(note.as_deref(), Some("Not all stories could be read."));
    material.stories.truncate(2);
    let note = suggest(&material).note;
    let expected = "Only 2 finished stories were found. Not all stories could be read.";
    assert_eq!(note.as_deref(), Some(expected));
    // Another gap says nothing about which stories there are.
    material.unread[0].what = Missing::Commits;
    let note = suggest(&material).note;
    assert_eq!(note.as_deref(), Some("Only 2 stories are finished."));
}

#[test]
fn a_story_serves_the_goal_if_it_shares_two_words_with_it() {
    let goal = "Customers can pay with their credit card";
    let of = |title: &str| reason_of(goal, done("PAY-1", title));
    assert_eq!(of("Card payments for customers"), Some(Reason::ServesGoal));
    assert_eq!(of("Card with a photo"), Some(Reason::LittleElse));
    // Small words and those of every goal don't count, nor does one word twice.
    assert_eq!(
        of("Users can log in with their phone"),
        Some(Reason::LittleElse)
    );
    assert_eq!(of("Card to card"), Some(Reason::LittleElse));
    let story = done("PAY-1", "Switch from red to blue");
    let reason = reason_of("Move from paper to cards", story);
    assert_eq!(reason, Some(Reason::LittleElse));
}

#[test]
fn the_same_word_twice_in_the_goal_counts_once() {
    let story = done("PAY-1", "Card for card holders");
    let reason = reason_of("Card, card and more cards for the shop", story);
    assert_eq!(reason, Some(Reason::LittleElse));
}

#[test]
fn a_goal_of_one_word_needs_only_that_word() {
    let of = |title: &str| reason_of("The checkout", done("PAY-1", title));
    assert_eq!(of("Faster checkout"), Some(Reason::ServesGoal));
    assert_eq!(of("Faster start"), Some(Reason::LittleElse));
}

#[test]
fn a_goal_without_a_telling_word_fits_nothing() {
    for goal in ["", "  ", "We can do more", "!?"] {
        let reason = reason_of(goal, done("PAY-1", "We can do more"));
        assert_eq!(reason, Some(Reason::LittleElse), "{goal}");
    }
}

#[test]
fn the_epic_and_each_criterion_can_serve_the_goal_too() {
    let goal = "Customers pay by card";
    let epic = Candidate {
        epic: Some("Card payments".into()),
        ..done("PAY-1", "Tidy up")
    };
    assert_eq!(reason_of(goal, epic), Some(Reason::ServesGoal));
    let criteria = |criteria: &[&str]| Candidate {
        criteria: criteria.iter().map(|&text| text.into()).collect(),
        ..done("PAY-1", "Tidy up")
    };
    let one = criteria(&["It is fast", "A customer sees the card"]);
    assert_eq!(reason_of(goal, one), Some(Reason::ServesGoal));
    let apart = criteria(&["A customer waits", "The card is blue"]);
    assert_eq!(reason_of(goal, apart), Some(Reason::LittleElse));
}

#[test]
fn a_goal_can_name_the_story() {
    let of = |goal: &str| reason_of(goal, done("PAY-1", "Tidy up"));
    assert_eq!(of("Finish PAY-1, then rest"), Some(Reason::ServesGoal));
    assert_eq!(of("finish pay-1"), Some(Reason::ServesGoal));
    assert_eq!(of("Finish PAY-12"), Some(Reason::LittleElse));
    assert_eq!(of("Finish XPAY-1"), Some(Reason::LittleElse));
}

#[test]
fn users_notice_a_story_but_no_bug_and_no_task() {
    let of = |kind: &str| reason_of("", of_kind(kind, done("PAY-1", "Tidy up")));
    for kind in ["Story", "story", " User Story ", "Feature", "New Feature"] {
        assert_eq!(of(kind), Some(Reason::UsersNotice), "{kind}");
    }
    for kind in ["Bug", "Task", "Sub-task", "Technical story", ""] {
        assert_eq!(of(kind), Some(Reason::LittleElse), "{kind}");
    }
}

#[test]
fn only_a_third_of_the_stories_can_be_large() {
    assert_eq!(large(&[8.0, 3.0, 3.0]), 1);
    assert_eq!(large(&[8.0, 5.0, 3.0, 3.0, 2.0, 1.0]), 2);
    // Without a difference nothing is large.
    assert_eq!(large(&[3.0, 3.0, 3.0]), 0);
    assert_eq!(large(&[5.0, 5.0, 5.0, 5.0, 1.0]), 0);
    assert_eq!(large(&[8.0, 1.0]), 0);
    assert_eq!(large(&[8.0]), 0);
}

#[test]
fn an_estimate_that_is_no_size_does_not_count() {
    assert_eq!(large(&[f32::NAN, f32::INFINITY, 8.0]), 0);
    assert_eq!(large(&[f32::INFINITY, 3.0, 2.0]), 0);
    assert_eq!(large(&[0.0, 0.0, 8.0]), 0);
    assert_eq!(large(&[f32::NAN, 8.0, 3.0, 2.0]), 1);
}

#[test]
fn open_stories_count_for_what_is_large() {
    let small = |key| Candidate {
        state: State::Open,
        ..sized(key, 2.0)
    };
    let stories = vec![sized("X-1", 5.0), small("X-2"), small("X-3")];
    assert_eq!(picked(&material(stories))[0].1, Reason::Large);
}

#[test]
fn every_reason_has_a_text() {
    let texts = [
        Reason::ServesGoal,
        Reason::UsersNotice,
        Reason::Large,
        Reason::LittleElse,
    ]
    .map(Reason::text);
    let expected = [
        "Fits the goal of the sprint",
        "A story that users may notice",
        "One of the largest",
        "Little else stands out",
    ];
    assert_eq!(texts, expected);
}
