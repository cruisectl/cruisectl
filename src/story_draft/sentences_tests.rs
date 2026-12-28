use super::*;

fn template(text: &str) -> Template {
    Template {
        text: text.into(),
        ..Template::default()
    }
}

fn story() -> Beginnings {
    template(include_str!("included/story.md")).beginnings()
}

fn without(text: &str, unsaid: &[&str]) -> String {
    let unsaid: Vec<String> = unsaid.iter().map(ToString::to_string).collect();
    story().without(text, &unsaid).0
}

#[test]
fn only_sentences_over_several_lines_are_begun() {
    assert_eq!(story().0, ["As a", "I want to", "so that"]);
    let german = "**Als**\n**möchte ich**\n**damit**\n";
    assert_eq!(
        template(german).beginnings().0,
        ["Als", "möchte ich", "damit"]
    );
    for other in [
        include_str!("included/bug.md"),
        include_str!("included/task.md"),
        "Approved by\n",
        "Say what changes, so that others\ncan follow it.\n",
        "- Shops\n- Customers\n",
        "```\nlet a\nlet b\n```\n",
        "| a\n| b\n",
    ] {
        assert_eq!(template(other).beginnings().0, [""; 0], "{other}");
    }
}

/// So an AI has written it into a real story.
#[test]
fn what_the_note_does_not_say_leaves_a_whole_sentence() {
    let whole = "## User story\n\nI want to have a function named is_even.\n\n## Notes\n";
    for text in [
        "As a The user is still open.\nI want to Have a function named is_even.\n\
         so that The benefit is still open.",
        "As a\nThe user is still open.\nI want to have a function named is_even,\n\
         so that\nThe benefit is still open.",
        "As a ???, I want to have a function named is_even, so that ???",
        "I want to have a function named is_even.",
    ] {
        let text = format!("## User story\n\n{text}\n\n## Notes\n");
        assert_eq!(without(&text, &["As a", "so that …"]), whole);
        assert_eq!(story().broken(whole), None);
    }
}

#[test]
fn a_sentence_that_loses_its_start_begins_with_a_capital_letter() {
    let text = "**As a** ?\n**I want to** pay,\n**so that** shops get their money.";
    assert_eq!(
        without(text, &["as a", "I want to"]),
        "**So that** shops get their money."
    );
    let text = "As a\nI want to\nso that";
    let story = story();
    let (left, gone) = story.without(text, &["As a", "I want to", "so that"].map(String::from));
    assert_eq!(
        (left.as_str(), gone),
        ("", vec!["As a", "I want to", "so that"])
    );
}

#[test]
fn a_good_story_stays_as_it_is() {
    for text in [
        "As a shop, I want to log in as a guest so that I save time.",
        "As a Stripe customer\nI want to pay by card\nso that Anna gets it.\n\nSo that is it.",
        "As an admin, I want to see The Hague, so that I know it.",
        "```\nAs a The user\n```\n\n- As a The user\n",
        "Als Kunde möchte ich zahlen, damit Firmen kaufen.",
        "",
    ] {
        assert_eq!(without(text, &[]), text);
        assert_eq!(story().broken(text), None, "{text}");
    }
}

#[test]
fn a_sentence_in_a_sentence_is_found() {
    for (text, broken) in [
        ("As a The user is still open.\nI want to pay.", "As a"),
        ("As a Customer. I want to pay.", "As a"),
        (
            "As a shop, I want to pay, so that The reason is open.",
            "so that",
        ),
        ("As a shop\nI want to\nso that I save time", "I want to"),
        ("As a **???**", "As a"),
    ] {
        assert_eq!(story().broken(text), Some(broken), "{text}");
    }
}
