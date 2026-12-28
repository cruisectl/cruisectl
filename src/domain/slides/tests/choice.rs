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
