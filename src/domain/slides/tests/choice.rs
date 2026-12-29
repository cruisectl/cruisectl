use super::*;
use crate::domain::fixtures::key;
use crate::domain::report::{ReportOf, Zone};

fn sprint() -> DemoMaterial {
    material(vec![
        done("PAY-1", "Refunds"),
        done("PAY-2", "Tidy up the logs"),
        done("PAY-3", "Webhooks"),
        done("PAY-4", "Exports"),
        open("PAY-5", "Card logos"),
    ])
}

fn chosen(choice: &SlideChoice, material: &DemoMaterial) -> Vec<String> {
    let slides = choice.slides(material).into_iter();
    slides.map(|slide| slide.story.key.0).collect()
}

fn with_words(material: &DemoMaterial, name: &str, words: &str) -> Slide {
    let mut stories = material.stories.iter();
    let candidate = stories.find(|candidate| candidate.story.key == key(name));
    Slide {
        better: words.into(),
        ..Slide::of(candidate.expect("the story"))
    }
}

fn suggested(material: &DemoMaterial) -> SlideChoice {
    let mut choice = SlideChoice::default();
    choice.follow(material);
    choice
}

#[test]
fn it_begins_with_what_is_suggested() {
    let choice = suggested(&sprint());

    assert_eq!(chosen(&choice, &sprint()), ["PAY-1", "PAY-2", "PAY-3"]);
    assert!(choice.has(&key("PAY-1")) && !choice.has(&key("PAY-4")));
}

#[test]
fn a_story_is_picked_and_dropped() {
    let mut choice = suggested(&sprint());

    choice.toggle(&line("PAY-4", "Exports"));
    choice.toggle(&line("PAY-1", "Refunds"));

    assert_eq!(chosen(&choice, &sprint()), ["PAY-2", "PAY-3", "PAY-4"]);
}

#[test]
fn the_order_of_the_user_stays() {
    let mut choice = suggested(&sprint());

    assert!(choice.move_by(&key("PAY-3"), -1));
    assert!(choice.move_by(&key("PAY-1"), 1));
    // It is at the end already, and the other has no slide.
    assert!(!choice.move_by(&key("PAY-2"), 1));
    assert!(!choice.move_by(&key("PAY-4"), -1));
    let mut newer = sprint();
    newer.stories.reverse();
    choice.follow(&newer);

    assert_eq!(chosen(&choice, &newer), ["PAY-3", "PAY-1", "PAY-2"]);
}

/// As long as the user has chosen nothing, the newest suggestion is the best one.
#[test]
fn another_look_can_suggest_more() {
    let mut choice = suggested(&material(vec![open("PAY-1", "Refunds")]));
    assert_eq!(chosen(&choice, &sprint()), [""; 0]);

    choice.follow(&sprint());
    assert_eq!(chosen(&choice, &sprint()).len(), 3);

    choice.toggle(&line("PAY-1", "Refunds"));
    choice.toggle(&line("PAY-2", "Tidy up the logs"));
    choice.toggle(&line("PAY-3", "Webhooks"));
    choice.follow(&sprint());
    assert_eq!(chosen(&choice, &sprint()), [""; 0]);
}

#[test]
fn a_story_that_was_dropped_keeps_its_text() {
    let now = sprint();
    let mut choice = suggested(&now);
    choice.edit(with_words(&now, "PAY-1", "Money comes back"), &now);

    choice.toggle(&line("PAY-1", "Refunds"));
    assert!(!choice.has(&key("PAY-1")));
    choice.toggle(&line("PAY-1", "Refunds"));

    let slides = choice.slides(&now);
    assert_eq!(slides[2].better, "Money comes back");
    assert!(choice.is_changed(&key("PAY-1")) && !choice.is_changed(&key("PAY-2")));
}

/// Otherwise a new title in Jira would never reach its slide.
#[test]
fn only_a_text_of_the_user_is_kept() {
    let mut choice = suggested(&sprint());
    let same = with_words(&sprint(), "PAY-1", "Refunds");
    choice.edit(same, &sprint());
    assert!(!choice.is_changed(&key("PAY-1")));

    let mut newer = sprint();
    newer.stories[0].story.title = Some("Faster refunds".into());

    assert_eq!(choice.slides(&newer)[0].better, "Faster refunds");
}

#[test]
fn a_text_is_safe_once_a_file_has_it() {
    let now = sprint();
    let mut choice = suggested(&now);
    assert_eq!(choice.unsaved(), [""; 0]);
    choice.edit(with_words(&now, "PAY-1", "Money comes back"), &now);
    assert_eq!(choice.unsaved(), ["PAY-1"]);

    choice.saved(&choice.slides(&now));
    assert_eq!(choice.unsaved(), [""; 0]);

    // The file has the text before this one.
    choice.edit(with_words(&now, "PAY-1", "Money is back"), &now);
    assert_eq!(choice.unsaved(), ["PAY-1"]);
    // A slide that isn't in the file isn't saved by it.
    choice.toggle(&line("PAY-1", "Refunds"));
    choice.saved(&choice.slides(&now));
    assert_eq!(choice.unsaved(), ["PAY-1"]);
    choice.toggle(&line("PAY-1", "Refunds"));
    choice.saved(&choice.slides(&now));
    assert_eq!(choice.unsaved(), [""; 0]);

    // The file only has the last one that was saved.
    choice.edit(with_words(&now, "PAY-1", "Money comes back"), &now);
    assert_eq!(choice.unsaved(), ["PAY-1"]);
}

/// The slide says so, and does not go on as if nothing had happened.
#[test]
fn a_chosen_story_that_is_gone_is_dropped_by_the_deck() {
    let mut choice = suggested(&sprint());
    choice.edit(
        with_words(&sprint(), "PAY-1", "Money comes back"),
        &sprint(),
    );
    let mut newer = sprint();
    newer.stories[0].state = StoryState::Open;
    newer.stories.remove(1);
    choice.follow(&newer);

    let deck = deck(&newer, choice.slides(&newer));

    assert_eq!(keys(&deck.dropped), ["PAY-1", "PAY-2"]);
    assert_eq!(deck.slides.len(), 1);
    // It can be finished again until the demo.
    assert_eq!(choice.unsaved(), ["PAY-1"]);
    assert_eq!(chosen(&choice, &sprint()), ["PAY-1", "PAY-2", "PAY-3"]);
}

#[test]
fn another_sprint_has_a_choice_of_its_own() {
    let sprint_of = |id| ReportOf::Sprint(id, Zone::of(&jiff::tz::TimeZone::UTC));
    let mut choice = SlideChoice::default();
    choice.turn_to(&sprint_of(42));
    choice.follow(&sprint());
    choice.toggle(&line("PAY-1", "Refunds"));
    choice.edit(with_words(&sprint(), "PAY-2", "Quiet logs"), &sprint());

    let other = material(vec![
        done("PAY-2", "Tidy up the logs"),
        done("PAY-9", "Search"),
    ]);
    choice.turn_to(&sprint_of(43));
    assert_eq!(chosen(&choice, &other), [""; 0]);
    choice.follow(&other);
    assert_eq!(chosen(&choice, &other), ["PAY-2", "PAY-9"]);
    assert_eq!(choice.unsaved(), ["PAY-2"]);

    choice.turn_to(&sprint_of(42));
    choice.follow(&sprint());
    assert_eq!(chosen(&choice, &sprint()), ["PAY-2", "PAY-3"]);

    // Nothing was chosen there, so the newest suggestion counts.
    let other = material(vec![done("PAY-9", "Search"), done("PAY-10", "Filters")]);
    choice.turn_to(&sprint_of(43));
    choice.follow(&other);
    assert_eq!(chosen(&choice, &other), ["PAY-9", "PAY-10"]);
    choice.turn_to(&sprint_of(43));
    assert_eq!(chosen(&choice, &other), ["PAY-9", "PAY-10"]);
}

fn from_ai(name: &str, better: &str) -> SlideText {
    SlideText {
        key: key(name),
        better: better.into(),
        for_whom: "Everyone in support".into(),
        show: "Give money back".into(),
    }
}

#[test]
fn an_ai_writes_only_what_is_better_for_whom_and_what_to_show() {
    let now = sprint();
    let mut choice = suggested(&now);
    let before = choice.slides(&now);

    let sent = choice.send(before.clone(), &now);
    let placed = choice.place_texts(&sent, vec![from_ai("PAY-2", "The logs are quiet")], &now);

    assert_eq!(placed, [key("PAY-2")]);
    let expected = Slide {
        better: "The logs are quiet".into(),
        for_whom: "Everyone in support".into(),
        show: "Give money back".into(),
        ..before[1].clone()
    };
    assert_eq!(
        choice.slides(&now),
        [before[0].clone(), expected, before[2].clone()]
    );
}

/// The user has written it while the AI was at work.
#[test]
fn a_text_that_changed_meanwhile_is_not_replaced() {
    let now = sprint();
    let mut choice = suggested(&now);
    let sent = choice.send(choice.slides(&now), &now);
    choice.edit(with_words(&now, "PAY-1", "Money comes back"), &now);

    let texts = vec![from_ai("PAY-1", "Refunds work"), from_ai("PAY-3", "Hooks")];
    let placed = choice.place_texts(&sent, texts, &now);

    assert_eq!(placed, [key("PAY-3")]);
    assert_eq!(choice.slides(&now)[0].better, "Money comes back");
    assert_eq!(choice.of_user(), [key("PAY-1")]);
}

#[test]
fn a_text_for_a_story_that_was_not_sent_is_left_out() {
    let now = sprint();
    let mut choice = suggested(&now);
    let before = choice.slides(&now);
    let sent = choice.send(before[..1].to_vec(), &now);

    let placed = choice.place_texts(&sent, vec![from_ai("PAY-2", "Quiet logs")], &now);

    assert_eq!(placed, []);
    assert_eq!(choice.slides(&now), before);
}

/// It was paid for, so the end of the program asks about it. But nobody has to be asked
/// before an AI writes it anew.
#[test]
fn a_text_of_an_ai_is_unsaved_but_not_the_users() {
    let now = sprint();
    let mut choice = suggested(&now);
    let sent = choice.send(choice.slides(&now), &now);
    choice.place_texts(&sent, vec![from_ai("PAY-1", "Refunds work")], &now);
    assert_eq!(choice.unsaved(), ["PAY-1"]);
    assert_eq!(choice.of_user(), []);

    let written = choice.slides(&now)[0].clone();
    // The editor was closed without a change.
    choice.edit(written.clone(), &now);
    assert_eq!(choice.of_user(), []);

    let words = "Refunds work again".to_string();
    choice.edit(
        Slide {
            better: words,
            ..written
        },
        &now,
    );
    assert_eq!(choice.of_user(), [key("PAY-1")]);
}

/// Without a change by the user the suggestion went on by itself before, and then a paid text
/// could lose its slide.
#[test]
fn texts_of_an_ai_keep_the_stories_that_they_are_for() {
    let now = sprint();
    let mut choice = suggested(&now);
    let sent = choice.send(choice.slides(&now), &now);
    choice.place_texts(&sent, vec![from_ai("PAY-1", "Refunds work")], &now);

    let mut newer = sprint();
    newer.stories.reverse();
    choice.follow(&newer);

    assert_eq!(chosen(&choice, &newer), ["PAY-1", "PAY-2", "PAY-3"]);
}

#[test]
fn an_answer_without_a_text_leaves_the_suggestion_as_it_is() {
    let now = sprint();
    let mut choice = suggested(&now);
    let sent = choice.send(choice.slides(&now), &now);
    choice.place_texts(&sent, Vec::new(), &now);

    let mut newer = sprint();
    newer.stories.reverse();
    choice.follow(&newer);

    assert_eq!(chosen(&choice, &newer), ["PAY-4", "PAY-3", "PAY-2"]);
}

/// The user liked the first one better, so they have to be asked before it goes.
#[test]
fn only_the_last_text_of_an_ai_is_not_the_users() {
    let now = sprint();
    let mut choice = suggested(&now);
    let sent = choice.send(choice.slides(&now), &now);
    choice.place_texts(&sent, vec![from_ai("PAY-1", "Refunds work")], &now);
    let first = choice.slides(&now)[0].clone();
    let sent = choice.send(choice.slides(&now), &now);
    choice.place_texts(&sent, vec![from_ai("PAY-1", "Money comes back")], &now);
    assert_eq!(choice.of_user(), []);

    choice.edit(first, &now);

    assert_eq!(choice.of_user(), [key("PAY-1")]);
}

/// The user looks at another sprint while the AI writes.
#[test]
fn a_text_finds_its_sprint_again() {
    let of = |id| ReportOf::Sprint(id, Zone::of(&jiff::tz::TimeZone::UTC));
    let now = sprint();
    let mut choice = SlideChoice::default();
    choice.turn_to(&of(42));
    choice.follow(&now);
    let sent = choice.send(choice.slides(&now), &now);

    let other = material(vec![done("PAY-9", "Search")]);
    choice.turn_to(&of(43));
    choice.follow(&other);
    let placed = choice.place_texts(&sent, vec![from_ai("PAY-1", "Refunds work")], &other);
    assert_eq!(placed, [key("PAY-1")]);
    // The suggestion for this one is as open as before.
    assert!(!choice.is_own_for(&of(43)));

    choice.turn_to(&of(42));
    let mut newer = sprint();
    newer.stories.reverse();
    choice.follow(&newer);
    assert_eq!(chosen(&choice, &newer), ["PAY-1", "PAY-2", "PAY-3"]);
    assert_eq!(choice.slides(&newer)[0].better, "Refunds work");
}

/// The program was paid, and its text is about what the story was then.
#[test]
fn a_new_title_in_jira_does_not_throw_a_text_away() {
    let now = sprint();
    let mut choice = suggested(&now);
    let sent = choice.send(choice.slides(&now), &now);
    let mut newer = sprint();
    newer.stories[0].story.title = Some("Faster refunds".into());
    choice.follow(&newer);

    let placed = choice.place_texts(&sent, vec![from_ai("PAY-1", "Refunds work")], &newer);

    assert_eq!(placed, [key("PAY-1")]);
    assert_eq!(choice.slides(&newer)[0].better, "Refunds work");
}

/// A text that was thrown away on purpose stays away.
#[test]
fn a_text_that_was_taken_back_meanwhile_is_not_replaced() {
    let now = sprint();
    let mut choice = suggested(&now);
    choice.edit(with_words(&now, "PAY-1", "Money comes back"), &now);
    let sent = choice.send(choice.slides(&now), &now);
    choice.edit(with_words(&now, "PAY-1", "Refunds"), &now);

    let placed = choice.place_texts(&sent, vec![from_ai("PAY-1", "Refunds work")], &now);

    assert_eq!(placed, []);
}

#[test]
fn a_sentence_that_is_no_title_is_whole_below_the_usual_one() {
    let now = sprint();
    for sentence in [
        "Customers can now see every refund in their account without calling support or writing a \
         mail.",
        "Kundinnen und Kunden sehen jede Erstattung sofort in ihrem Konto und müssen nicht mehr \
         anrufen.",
    ] {
        let mut choice = suggested(&now);
        let sent = choice.send(choice.slides(&now), &now);
        choice.place_texts(&sent, vec![from_ai("PAY-1", sentence)], &now);

        let slides = choice.slides(&now);
        assert_eq!(slides[0].title(), "Refunds");
        let text = deck(&now, slides).markdown(AgentsOnSlides::LeftOut);
        assert!(
            text.contains(&format!("# Refunds\n\n{sentence}\n")),
            "{text}"
        );
        assert!(!text.contains("Not whole"), "{text}");
    }
    let mut choice = suggested(&now);
    let sent = choice.send(choice.slides(&now), &now);
    choice.place_texts(&sent, vec![from_ai("PAY-1", "Money comes back")], &now);
    assert_eq!(choice.slides(&now)[0].better, "Money comes back");
}

fn with_criterion(text: &str) -> DemoMaterial {
    let mut material = sprint();
    material.stories[0].criteria = vec![text.into()];
    material
}

/// Only a title, as if the AI had nothing to say about the rest.
fn title_from_ai(better: &str) -> SlideText {
    SlideText {
        for_whom: String::new(),
        show: String::new(),
        ..from_ai("PAY-1", better)
    }
}

#[test]
fn what_an_ai_leaves_empty_stays_on_the_slide() {
    let now = with_criterion("A mail says it");
    let mut choice = suggested(&now);
    let own = Slide {
        for_whom: "Support".into(),
        ..choice.slides(&now)[0].clone()
    };
    choice.edit(own, &now);
    let sent = choice.send(choice.slides(&now), &now);

    choice.place_texts(&sent, vec![title_from_ai("Money comes back")], &now);

    let slide = &choice.slides(&now)[0];
    let texts = (&*slide.better, &*slide.for_whom, &*slide.show);
    assert_eq!(texts, ("Money comes back", "Support", "A mail says it"));
}

/// Neither the AI nor the user has written them.
#[test]
fn details_beside_a_text_of_an_ai_follow_jira() {
    let old = with_criterion("Old");
    let new = with_criterion("New");
    // They can change while the AI writes, or later.
    for at_answer in [&old, &new] {
        let mut choice = suggested(&old);
        let sent = choice.send(choice.slides(&old), &old);
        choice.follow(at_answer);
        choice.place_texts(&sent, vec![title_from_ai("Money comes back")], at_answer);
        choice.saved(&choice.slides(at_answer));
        choice.follow(&new);

        let slide = &choice.slides(&new)[0];
        assert_eq!(
            (&*slide.details, &*slide.show),
            (&["New".into()][..], "New")
        );
        assert_eq!(slide.better, "Money comes back");
        assert_eq!(choice.of_user(), []);
        assert_eq!(choice.unsaved(), [""; 0]);
        // An editor that was closed without a change says nothing about them.
        choice.edit(slide.clone(), &new);
        assert_eq!(choice.of_user(), []);
    }
}

#[test]
fn details_of_the_user_stay_beside_a_text_of_an_ai() {
    let old = with_criterion("Old");
    let new = with_criterion("New");
    let mine = |slide: &Slide| Slide {
        details: vec!["Mine".into()],
        ..slide.clone()
    };
    let mut choice = suggested(&old);
    choice.edit(mine(&choice.slides(&old)[0]), &old);
    let sent = choice.send(choice.slides(&old), &old);
    choice.place_texts(&sent, vec![from_ai("PAY-1", "Money comes back")], &old);
    choice.follow(&new);
    assert_eq!(choice.slides(&new)[0].details, ["Mine"]);

    // And if they were written after it.
    let mut choice = suggested(&old);
    let sent = choice.send(choice.slides(&old), &old);
    choice.place_texts(&sent, vec![from_ai("PAY-1", "Money comes back")], &old);
    choice.edit(mine(&choice.slides(&old)[0]), &old);
    choice.follow(&new);
    assert_eq!(choice.slides(&new)[0].details, ["Mine"]);
    assert_eq!(choice.of_user(), [key("PAY-1")]);
}

/// The user asked for a second one, and Jira changed before it came.
#[test]
fn newer_details_are_no_change_of_the_user() {
    let old = with_criterion("Old");
    let new = with_criterion("New");
    let mut choice = suggested(&old);
    let sent = choice.send(choice.slides(&old), &old);
    choice.place_texts(&sent, vec![from_ai("PAY-1", "Money comes back")], &old);
    let sent = choice.send(choice.slides(&old), &old);
    choice.follow(&new);

    let placed = choice.place_texts(&sent, vec![from_ai("PAY-1", "Refunds work")], &new);

    assert_eq!(placed, [key("PAY-1")]);
    let slide = &choice.slides(&new)[0];
    assert_eq!(
        (&*slide.better, &*slide.details),
        ("Refunds work", &["New".into()][..])
    );
}
