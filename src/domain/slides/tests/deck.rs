use super::*;

fn slides(material: &DemoMaterial, keys: &[&str]) -> Vec<Slide> {
    let of = |key: &&str| {
        let mut stories = material.stories.iter();
        let found = stories.find(|candidate| candidate.story.key.0 == **key);
        Slide::of(found.expect("a story"))
    };
    keys.iter().map(of).collect()
}

fn slide_keys(deck: &Deck) -> Vec<&str> {
    let slides = deck.slides.iter();
    slides.map(|slide| slide.story.key.0.as_str()).collect()
}

fn sprint() -> DemoMaterial {
    material(vec![
        done("PAY-1", "Pay by card"),
        done("PAY-2", "Print a bill"),
        open("PAY-3", "Pay by phone"),
        unknown("PAY-4", "Pay by post"),
        done("PAY-5", "Tidy up"),
    ])
}

#[test]
fn an_open_story_is_never_a_slide() {
    let sprint = sprint();
    let deck = deck(&sprint, slides(&sprint, &["PAY-3", "PAY-4", "PAY-1"]));
    assert_eq!(slide_keys(&deck), ["PAY-1"]);
    assert_eq!(keys(&deck.dropped), ["PAY-3", "PAY-4"]);
}

#[test]
fn a_story_that_left_the_sprint_gets_no_slide() {
    let before = sprint();
    let chosen = slides(&before, &["PAY-1", "PAY-2"]);
    let mut now = before;
    now.stories.remove(0);
    let deck = deck(&now, chosen);
    assert_eq!(slide_keys(&deck), ["PAY-2"]);
    assert_eq!(keys(&deck.dropped), ["PAY-1"]);
}

#[test]
fn every_story_of_the_sprint_is_in_one_place() {
    let sprint = sprint();
    let deck = deck(&sprint, slides(&sprint, &["PAY-2"]));
    assert_eq!(slide_keys(&deck), ["PAY-2"]);
    assert_eq!(keys(&deck.also), ["PAY-1", "PAY-5"]);
    assert_eq!(keys(&deck.next), ["PAY-3"]);
    assert_eq!(keys(&deck.unknown), ["PAY-4"]);
    assert_eq!(keys(&deck.dropped), [""; 0]);
}

#[test]
fn the_order_and_the_texts_of_the_user_stay() {
    let sprint = sprint();
    let mut chosen = slides(&sprint, &["PAY-5", "PAY-1"]);
    chosen[0].better = "Less to look for".into();
    let deck = deck(&sprint, chosen);
    assert_eq!(slide_keys(&deck), ["PAY-5", "PAY-1"]);
    assert_eq!(deck.slides[0].better, "Less to look for");
}

/// The slides may have been chosen some time ago.
#[test]
fn a_slide_has_the_newest_facts_about_its_story() {
    let mut sprint = sprint();
    let mut chosen = slides(&sprint, &["PAY-1"]);
    chosen[0].better = "Pay without cash".into();
    chosen[0].for_whom = "customers".into();
    chosen[0].details = vec!["In all shops".into()];
    chosen[0].picture = Some("card.png".into());
    chosen[0].show = "Pay".into();
    let pr = PrId {
        repo: "shop/pay".into(),
        number: 7,
    };
    let now = &mut sprint.stories[0];
    now.story.link = Some("https://new.example/browse/PAY-1".into());
    now.by_agent = true;
    now.prs = vec![PrLine { pr, link: None }];
    let expected = Slide {
        story: now.story.clone(),
        prs: now.prs.clone(),
        by_agent: true,
        ..chosen[0].clone()
    };
    assert_eq!(deck(&sprint, chosen).slides, [expected]);
}

#[test]
fn a_story_gets_only_one_slide() {
    let sprint = sprint();
    let deck = deck(&sprint, slides(&sprint, &["PAY-1", "PAY-2", "PAY-1"]));
    assert_eq!(slide_keys(&deck), ["PAY-1", "PAY-2"]);
    assert_eq!(keys(&deck.dropped), [""; 0]);
}

#[test]
fn what_could_not_be_read_goes_with_the_slides() {
    let mut sprint = sprint();
    sprint.goal = Some("Pay by card".into());
    sprint.unread = vec![unread_stories()];
    let deck = deck(&sprint, Vec::new());
    assert_eq!(deck.unread, [unread_stories()]);
    assert_eq!(
        (&deck.title[..], deck.goal.as_deref()),
        ("Sprint 12", Some("Pay by card"))
    );
}

#[test]
fn without_an_agent_a_slide_has_the_title_and_the_criteria() {
    let pr = PrLine {
        pr: PrId {
            repo: "shop/pay".into(),
            number: 7,
        },
        link: None,
    };
    let candidate = DemoStory {
        criteria: vec!["It is safe".into(), "It is fast".into()],
        prs: vec![pr.clone()],
        by_agent: true,
        ..done("PAY-1", "Pay by card")
    };
    let expected = Slide {
        story: line("PAY-1", "Pay by card"),
        better: "Pay by card".into(),
        for_whom: String::new(),
        details: vec!["It is safe".into(), "It is fast".into()],
        picture: None,
        show: "It is safe\nIt is fast".into(),
        prs: vec![pr],
        by_agent: true,
    };
    assert_eq!(Slide::of(&candidate), expected);
}

#[test]
fn without_criteria_the_title_says_what_to_show() {
    let slide = Slide::of(&done("PAY-1", "Pay by card"));
    assert_eq!(
        (slide.show.as_str(), slide.details.len()),
        ("Pay by card", 0)
    );
}

#[test]
fn a_story_without_a_title_has_its_key() {
    let mut candidate = done("PAY-1", " ");
    assert_eq!(Slide::of(&candidate).better, "PAY-1");
    candidate.story.title = None;
    assert_eq!(Slide::of(&candidate).better, "PAY-1");
}

#[test]
fn many_criteria_are_all_in_the_notes_but_not_on_the_slide() {
    let criteria: Vec<String> = (1..=8).map(|at| format!("Point {at}")).collect();
    let candidate = DemoStory {
        criteria: criteria.clone(),
        ..done("PAY-1", "Pay by card")
    };
    let slide = Slide::of(&candidate);
    assert_eq!(slide.details, criteria[..5]);
    assert_eq!(slide.show, criteria.join("\n"));
}

#[test]
fn texts_from_outside_are_clean_when_the_user_gets_them() {
    let candidate = DemoStory {
        criteria: vec!["one\ntwo\u{1b}[31m".into(), " \n ".into()],
        ..done("PAY-1", "Pay\nby \u{202e}card")
    };
    let slide = Slide::of(&candidate);
    assert_eq!(slide.better, "Pay by card");
    assert_eq!(slide.details.len(), 1);
    assert!(slide.details[0].starts_with("one two"));
    assert!(!slide.show.contains(['\u{1b}', '\n']));
}
