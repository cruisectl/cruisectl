use super::*;

const NOTE: &str = "Pay by invoice";

fn left(text: &str, words: &str) -> String {
    without(text, words, NOTE).unwrap_or_else(|| "unclear".into())
}

#[test]
fn the_named_words_go_and_a_whole_sentence_stays() {
    for (text, words, after) in [
        (
            "## Story\n\nAs a The user is open.\nI want to pay.\n\n## Notes\n\nNo.",
            "As a The user is open.",
            "## Story\n\nI want to pay.\n\n## Notes\n\nNo.",
        ),
        (
            "I want to pay,\nso that The benefit is open.\n\nNo.",
            "so that The benefit is open.",
            "I want to pay.\n\nNo.",
        ),
        (
            "As a\nThe user is open.\nI want to pay",
            "As a\nThe user is open.",
            "I want to pay",
        ),
        ("As a ???, I want to pay.", "As a ???", "I want to pay."),
        (
            "As a shop, I want to pay, so that ???",
            "so that ???",
            "As a shop, I want to pay.",
        ),
        (
            "**I want to** pay **so that** ???\n",
            "**so that** ???",
            "**I want to** pay.\n",
        ),
        ("- As a ???\n- I want to pay", "As a ???", "- I want to pay"),
        (
            "- Als ???, möchte ich zahlen",
            "Als ???",
            "- Möchte ich zahlen",
        ),
        (
            "I want to pay\n- so that ???",
            "so that ???",
            "I want to pay\n",
        ),
        (
            "so that it is open.\nThe invoice has a number.",
            "so that it is open.",
            "The invoice has a number.",
        ),
    ] {
        assert_eq!(left(text, words), after, "{text}");
    }
}

/// Only what the AI has named goes, wherever such words stand too.
#[test]
fn other_words_stay() {
    for (text, words, after) in [
        (
            "Als Kunde, der damit zahlt,\nmöchte ich Rechnungen sehen\ndamit der Nutzen ist unklar.",
            "damit der Nutzen ist unklar.",
            "Als Kunde, der damit zahlt,\nmöchte ich Rechnungen sehen.\n",
        ),
        (
            "Given customers pay and then leave\nWhen they come back\nThen it is open.",
            "Then it is open.",
            "Given customers pay and then leave\nWhen they come back.\n",
        ),
        (
            "I want to pay.\n\n## Notes\n\nAs a result of the law, it has a number.",
            "",
            "I want to pay.\n\n## Notes\n\nAs a result of the law, it has a number.",
        ),
        (
            "As a shop I want to pay so that it is open. The invoice has a number.",
            "so that it is open.",
            "As a shop I want to pay. The invoice has a number.",
        ),
        (
            "I want to pay\nso that it is open. The invoice has a number.",
            "so that it is open.",
            "I want to pay.\nThe invoice has a number.",
        ),
        (
            "I want to pay so that it is open.\nThe invoice has a number.",
            "so that it is open.",
            "I want to pay.\nThe invoice has a number.",
        ),
        (
            "I want to pay, so that ???\n- item",
            "so that ???",
            "I want to pay.\n- item",
        ),
        (
            "As a shop, I want to ???, so that I save.",
            "I want to ???",
            "As a shop, so that I save.",
        ),
        // The only sentence below a heading can say it.
        (
            "## Notes\n\nWho pays is open.",
            "Who pays is open.",
            "## Notes\n\nWho pays is open.",
        ),
    ] {
        assert_eq!(left(text, words), after, "{text}");
    }
}

#[test]
fn nothing_goes_if_it_is_not_clear_what() {
    for (text, words) in [
        ("As a result of the law, it has a number.", "As a"),
        ("As a shop I want to pay", "As a user who is open"),
        (
            "Then it is open.\nWhen it rains\nThen it is open.",
            "Then it is open.",
        ),
        ("## Story\n\nIt is open.", "## Story\n\nIt is open."),
        ("I want to repay it.", "pay it."),
        ("I want to pay.", "As a user who is open"),
        ("I pay so that it's open why.", "so that it is open why."),
        (
            "Als Kunde zahle ich, damit der Nutzen noch unklar ist.",
            "damit der Nutzen unklar ist.",
        ),
        // The wish of the note would go too.
        (
            "As a user who is open, I want to pay by invoice.\n\nShops ask.",
            "As a user who is open, I want to pay by invoice.",
        ),
        (
            "As a ???\nI want to pay with invoices\nso that ???\n\nShops ask.",
            "As a ???\nI want to pay with invoices\nso that ???",
        ),
    ] {
        assert_eq!(without(text, words, NOTE), None, "{text}");
    }
}

#[test]
fn a_note_of_short_words_keeps_them_too() {
    let text = "As a ???, I want to pay by card.\n\nShops ask.";
    assert_eq!(
        without(text, "As a ???, I want to pay by card.", "Pay by card"),
        None
    );
    // Also those that say a lot, or if the AI names two beginnings at once.
    for (text, note) in [
        (
            "As a user of SSO that is open.\n\nShops ask.",
            "Shops should have SSO",
        ),
        (
            "so that 30 days are open.\n\nShops ask.",
            "Shops should wait 30 days",
        ),
        (
            "As a ???, I want to pay by card.\n\nShops ask.",
            "Shops should pay by card",
        ),
        (
            "Als ???, möchte ich zahlen.\n\nShops ask.",
            "Shops sollen zahlen",
        ),
        (
            "I want to ??? so that I save.\n\nShops ask.",
            "Shops should save",
        ),
    ] {
        let words = text.lines().next().expect("a line");
        assert_eq!(without(text, words, note), None, "{text}");
    }
    let left = without(text, "As a ???", "Pay by card").expect("clear");
    assert_eq!(left, "I want to pay by card.\n\nShops ask.");
}

#[test]
fn a_sentence_that_stops_is_found() {
    for text in [
        "As a The intended user is still open.\nI want to pay.",
        "As a\nThe user is open.",
        "As an The user is open.",
        "- As a The user is open.",
        "**As a** The user is open.",
        "As a shop, I want to pay so that It is open.",
        "As a shop, I want to pay so that ???",
        "As a shop, I want to pay so that\n\n## Notes",
        "Als Der Nutzer ist noch unklar.\nmöchte ich zahlen",
        "Ich zahle, damit Die Firma es weiss.",
        "As a ...\nI want to pay",
        "I want to …",
        "Ich zahle,\ndamit",
        "As a",
    ] {
        assert!(is_broken(text), "{text}");
    }
}

#[test]
fn a_good_sentence_is_not_broken() {
    for text in [
        "As a shop, I want to pay by invoice, so that I save time.",
        "Given Anna is logged in.\nWhen Anna pays.\nThen Anna sees a receipt.",
        "As a No-code developer\nI want to pay\nso that A/B tests are easy.",
        "I want to go to The Hague, so that Anna can pay.",
        "Owner team Payments\nChannel payments-help",
        "Say below what changes and\nwhy it helps the shops",
        "Als Kunde möchte ich Rechnungen sehen, damit Firmen zahlen.",
        "We chose plan A. This is it.\n\nWe chose plan A\nThis is it.",
        "- This is what I agree to\n- The user pays",
        "- The button should do that\n- Same as option a\n- Anna kennt sich nicht aus damit",
        "Go to This Week. Change the title to …",
        "```\nas a The user\n```\n\n## What this belongs to\n\nThe shop.",
        "",
    ] {
        assert!(!is_broken(text), "{text}");
    }
}

#[test]
fn a_verb_behind_want_to_is_small() {
    let note = "Pay it. Have it: See Stripe, slack my team";
    for (text, after) in [
        ("I want to Have it", "I want to have it"),
        ("**I want to** Have it", "**I want to** have it"),
        ("I want to\nPay", "I want to\npay"),
        ("I want to See it", "I want to see it"),
        ("I want to Stripe it", "I want to Stripe it"),
        (
            "I want to SMS it. Want to Pay",
            "I want to SMS it. Want to Pay",
        ),
        ("Relates to Anna", "Relates to Anna"),
        ("## What we want to\n\nPay", "## What we want to\n\nPay"),
        ("I want to ", "I want to "),
    ] {
        assert_eq!(going_on(text, note), after);
    }
}
