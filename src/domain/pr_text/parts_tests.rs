use super::super::private::{Private, StoryNames, nothing_private};
use super::*;

/// Lines of stories as teams write them, and what an agent could quote of each.
const QUOTES: &[(&str, &str)] = &[
    // A label with a sign
    (
        "AC1: Refunds arrive in two days",
        "Refunds arrive in two days",
    ),
    ("AC 1 - Refunds arrive soon", "Refunds arrive soon"),
    ("AC-1. Refunds arrive soon", "Refunds arrive soon"),
    ("AC1:Refunds arrive soon", "Refunds arrive soon"),
    ("AC #1 \u{2013} Refunds arrive soon", "Refunds arrive soon"),
    ("AC1 \u{2014} Refunds arrive soon", "Refunds arrive soon"),
    ("AC.1.2) Refunds arrive soon", "Refunds arrive soon"),
    ("(AC1) PIN is ok", "PIN is ok"),
    ("[Must] Visa works", "Visa works"),
    ("Must: visa works", "visa works"),
    ("Must have | Visa works", "Visa works"),
    ("Criterion 1: Refunds arrive soon", "Refunds arrive soon"),
    ("Acceptance criterion no 1: It is ok", "It is ok"),
    ("AK 3: Geld kommt an", "Geld kommt an"),
    ("Kriterium 3) Geld kommt an", "Geld kommt an"),
    (
        "Crit\u{e8}re 1 : le client re\u{e7}oit son argent",
        "le client re\u{e7}oit son argent",
    ),
    (
        "Criterio 2: el turista recibe dinero",
        "el turista recibe dinero",
    ),
    (
        "\u{41a}\u{440}\u{438}\u{442}\u{435}\u{440}\u{438}\u{439} 1: \u{434}\u{435}\u{43d}\u{44c}\u{433}\u{438} \u{43f}\u{440}\u{438}\u{445}\u{43e}\u{434}\u{44f}\u{442}",
        "\u{434}\u{435}\u{43d}\u{44c}\u{433}\u{438} \u{43f}\u{440}\u{438}\u{445}\u{43e}\u{434}\u{44f}\u{442}",
    ),
    ("P1: Must: Visa works", "Visa works"),
    ("Backend: Refund vouchers", "Refund vouchers"),
    ("Shop / Pay by card", "Pay by card"),
    ("Shop > Checkout: Pay by card", "Pay by card"),
    ("\u{2705} visa works", "visa works"),
    ("Done \u{2705} visa works", "visa works"),
    ("TODO => visa works", "visa works"),
    ("Step 1 \u{2192} visa works", "visa works"),
    ("AC1\nvisa works", "visa works"),
    ("AC1\tvisa works", "visa works"),
    // Numbers
    ("1/ visa works", "visa works"),
    ("1\u{fe0f}\u{20e3} visa works", "visa works"),
    ("\u{2460} visa works", "visa works"),
    ("1 visa works", "visa works"),
    ("1.Visa works", "Visa works"),
    ("1.2.3 Visa works", "Visa works"),
    ("1a) visa works", "visa works"),
    ("II. Visa works", "Visa works"),
    ("\u{a7} 3 Visa works", "Visa works"),
    ("2026-12-26: Visa works", "Visa works"),
    // A label without a sign
    ("AC1 Refunds arrive soon", "Refunds arrive soon"),
    ("AC 1 visa works", "visa works"),
    ("MUST visa works", "visa works"),
    ("PAY-7 visa works", "visa works"),
    ("**AC1** Refunds arrive soon", "Refunds arrive soon"),
    ("_Must_ refunds arrive soon", "refunds arrive soon"),
    ("Criterion refunds arrive soon", "refunds arrive soon"),
    ("Kriterium Geld kommt schnell", "Geld kommt schnell"),
    (
        "Acceptance criterion 1 refunds arrive soon",
        "refunds arrive soon",
    ),
    // Steps of scenarios
    ("Then Contoso gets a refund", "Contoso gets a refund"),
    ("And then Contoso gets a refund", "Contoso gets a refund"),
    ("Then visa works", "visa works"),
    (
        "When paid by card, then Contoso gets a refund",
        "Contoso gets a refund",
    ),
    (
        "Given a shop, when it pays back, Contoso hears it",
        "Contoso hears it",
    ),
    (
        "Given a card When it expires Then Contoso hears it",
        "Contoso hears it",
    ),
    (
        "If the old card has expired then Contoso hears it",
        "Contoso hears it",
    ),
    (
        "Wenn die alte Karte abgelaufen ist dann zahlt Contoso nichts",
        "zahlt Contoso nichts",
    ),
    ("Dann bekommt Contoso Geld", "bekommt Contoso Geld"),
    (
        "Angenommen eine Karte ist abgelaufen",
        "eine Karte ist abgelaufen",
    ),
    (
        "Alors le client re\u{e7}oit son argent",
        "le client re\u{e7}oit son argent",
    ),
    (
        "Entonces el turista recibe dinero",
        "el turista recibe dinero",
    ),
    ("Allora il turista riceve soldi", "il turista riceve soldi"),
    ("Dan krijgt Contoso geld terug", "krijgt Contoso geld terug"),
    ("Wtedy klient dostaje zwrot", "klient dostaje zwrot"),
    ("Scenario: Contoso pays back", "Contoso pays back"),
    ("Scenario Outline: Contoso pays back", "Contoso pays back"),
    // User stories
    ("As a shop, I can pay by card", "I can pay by card"),
    ("As a shop, I can pay by card", "pay by card"),
    ("The user can pay by card", "pay by card"),
    // A note behind it
    ("Refunds arrive soon (must)", "Refunds arrive soon"),
    ("Visa works [AC1]", "Visa works"),
    ("Visa works - must", "Visa works"),
    ("Refunds arrive soon, see PAY-7", "Refunds arrive soon"),
    ("AC1 | Refunds arrive soon | high", "Refunds arrive soon"),
    ("AC1: Refunds arrive soon (must)", "Refunds arrive soon"),
    ("Refunds: arrive soon. Fees are gone.", "Fees are gone"),
    // Anything else
    (
        "[ ] FE: Dropdown lists countries",
        "Dropdown lists countries",
    ),
    ("(optional) Export as CSV", "Export as CSV"),
    ("Edge case #3: empty cart warns", "empty cart warns"),
    (
        "given an expired coupon when I pay then a warning appears",
        "a warning appears",
    ),
    (
        "As an admin I want to ban users so that spam stops",
        "ban users",
    ),
    (
        "As an admin I want to ban users so that spam stops",
        "spam stops",
    ),
    ("The system must lock accounts", "lock accounts"),
    ("Ensure that coupons expire", "coupons expire"),
    (
        "Codes expire at midnight and mails go out",
        "Codes expire at midnight",
    ),
    ("Codes expire at midnight and mails go out", "mails go out"),
    ("[Contoso][Shop] Coupon codes", "Coupon codes"),
    ("@smoke codes expire", "codes expire"),
    ("R7 = codes expire", "codes expire"),
    ("R7… codes expire", "codes expire"),
    ("Codes expire #high", "Codes expire"),
    ("Codes expire PAY-7", "Codes expire"),
    ("Criterion 1 visa works", "visa works"),
    (
        "**If the card is old** refunds arrive soon",
        "refunds arrive soon",
    ),
    ("Show Contoso refunds", "Contoso refunds"),
    ("ac1 visa works", "visa works"),
    ("1st codes expire", "codes expire"),
    ("カートが空です", "カートが空です"),
    ("Codes expire // high", "Codes expire"),
    ("条件1: カートが空です", "カートが空です"),
    // Written for a reader
    (
        "\"AC1\": \u{201c}Refunds arrive soon\u{201d}",
        "Refunds arrive soon",
    ),
    ("* **Must:** `visa` works", "visa works"),
];

fn beside<T>(line: &str, look: impl FnOnce(&Private<'_>) -> T) -> T {
    let texts = [line.to_string()];
    let story = StoryNames {
        is_open: false,
        titles: &[],
        texts: &texts,
        site: None,
    };
    look(&Private {
        story: Some(story),
        ..nothing_private()
    })
}

/// The quotes that somebody could still read.
fn told_by(quotes: &[(&str, &str)]) -> Vec<String> {
    let mut told = Vec::new();
    for &(line, quote) in quotes {
        let text = format!("Now {quote}.");
        let out = beside(line, |private| private.taken_out(&text));
        let is_title = beside(line, |private| private.is_title_of_story(quote));
        let hidden = quote.replacen(' ', "** **", 1);
        let is_seen = beside(line, |private| private.count_in(&hidden) > 0);
        if out.contains(quote) || !is_title || !is_seen {
            told.push(format!("{line:?}: {out:?} {is_title} {is_seen}"));
        }
    }
    told
}

#[test]
fn a_criterion_is_found_without_its_label() {
    assert_eq!(told_by(QUOTES), Vec::<String>::new());
}

/// Otherwise, usual words would be missing in what an agent says.
#[test]
fn a_part_that_says_nothing_about_the_story_stays() {
    for (line, words) in [
        ("404 is shown", "is shown"),
        ("100% is shown", "is shown"),
        ("10:30 is shown", "is shown"),
        ("Then it works", "it works"),
        ("Contoso sees the total in the list", "in the list"),
        ("Refunds arrive in two days", "in two days"),
        ("Add unit tests", "unit tests"),
        ("Show error message", "error message"),
        ("If paid, it is shown", "it is shown"),
        ("The page pay.it is shown", "it is shown"),
        (
            "src/pay/form.rs: Refunds arrive",
            "the file src/pay/form.rs",
        ),
    ] {
        let text = format!("Now {words}.");
        let out = beside(line, |private| private.taken_out(&text));
        assert_eq!(out, text, "{line}");
    }
}

/// A dull title does no harm, so a title can say less by chance.
#[test]
fn a_title_with_two_words_of_the_story_is_one_of_the_story() {
    for (line, title) in [
        ("Verify coupons expire", "Coupons expire"),
        ("High codes expire", "fix: codes expire"),
        ("Show error message", "Add an error message"),
        (
            "\u{422}\u{43e}\u{433}\u{434}\u{430} \u{43a}\u{43e}\u{440}\u{437}\u{438}\u{43d}\u{430} \u{43f}\u{443}\u{441}\u{442}\u{430}",
            "\u{43a}\u{43e}\u{440}\u{437}\u{438}\u{43d}\u{430} \u{43f}\u{443}\u{441}\u{442}\u{430}",
        ),
    ] {
        assert!(
            beside(line, |private| private.is_title_of_story(title)),
            "{line}"
        );
        let text = format!("Now {title}.");
        assert_eq!(beside(line, |private| private.taken_out(&text)), text);
    }
    for (line, title) in [
        ("404 is shown", "Say which card is shown"),
        ("Verify it works", "It works"),
    ] {
        assert!(
            !beside(line, |private| private.is_title_of_story(title)),
            "{line}"
        );
    }
}

#[test]
fn a_text_without_words_has_no_parts() {
    for text in ["", " ", "?!", "Visa", "- : -", "AC1:", "Use <run> }"] {
        assert_eq!(parts(text, Which::ForTitles), Vec::<&str>::new(), "{text}");
    }
}

/// One word of these says something, and with an amount or a name it is the whole criterion.
const AMOUNTS_AND_NAMES: &[(&str, &str)] = &[
    ("Then Contoso gets 20% off", "Contoso gets 20% off"),
    ("AC1 Contoso gets 20% off", "Contoso gets 20% off"),
    ("Criterion 1 Contoso gets 20% off", "Contoso gets 20% off"),
    ("Then the discount is 20%", "the discount is 20%"),
    ("Then the discount is 20 %", "discount is 20 %"),
    ("AC1 The fee is 5%", "The fee is 5%"),
    ("Then the limit is 3", "the limit is 3"),
    ("Then the limit is two", "the limit is two"),
    ("And the price is $49", "the price is $49"),
    ("Dann zahlt Contoso nur 5%", "zahlt Contoso nur 5%"),
    ("Then only Contoso gets it", "only Contoso gets it"),
    ("Dann ist der Rabatt da", "ist der Rabatt da"),
    ("Then costs 49", "costs 49"),
    ("AC1 Fee: 5%", "Fee: 5%"),
    ("Verify the fee is 5%", "the fee is 5%"),
    ("Ensure that the fee is 5%", "the fee is 5%"),
    ("Verify only Contoso gets it", "only Contoso gets it"),
    // Another half of the sentence
    ("When it is paid, the fee is 5%", "the fee is 5%"),
    ("If it is old, Contoso gets 20% off", "Contoso gets 20% off"),
    ("Contoso gets 20% off if it is paid", "Contoso gets 20% off"),
    // Nothing but the amount
    ("Then 20% off", "20% off"),
    ("Then it is $49", "it is $49"),
    ("Then up to 5 \u{20ac}", "up to 5 \u{20ac}"),
];

#[test]
fn a_short_step_with_an_amount_or_a_name_is_found() {
    assert_eq!(told_by(AMOUNTS_AND_NAMES), Vec::<String>::new());
}

/// Such words are in many texts and tell nothing about the story.
#[test]
fn a_number_without_a_story_around_it_stays() {
    for (line, words) in [
        ("Refunds arrive in 2 days", "in 2 days"),
        ("Coverage is 100%", "is 100%"),
        ("Supports Java 21", "Java 21"),
        ("When it is 2 or more", "2 or more"),
        ("Then Contoso sees it", "sees it"),
        ("AC1 Show it", "Show it"),
        ("AC1 It is shown", "It is shown"),
    ] {
        let text = format!("Now {words}.");
        let out = beside(line, |private| private.taken_out(&text));
        assert_eq!(out, text, "{line}");
    }
    // A dull title does no harm.
    let is_title = |line: &str, title: &str| beside(line, |p| p.is_title_of_story(title));
    assert!(is_title("Then it is 5", "It is 5"));
    assert!(!is_title("Then it is so", "Say why it is so"));
}

/// The engine does nothing else meanwhile, and a story can have data that somebody pasted.
#[test]
fn the_work_grows_with_a_line_and_not_faster() {
    let looked_at = |line: &str| {
        let words = words(line);
        let all = cuts(line, &words);
        let all = all.iter().map(|cut| cut.left_out.len() + cut.part.len());
        (all.sum::<usize>(), words.len())
    };
    for (name, piece) in [
        ("pasted data", "\"field\": \"value 7\", "),
        ("a list", "visa, "),
        ("halves", "and the card is old "),
        ("one sentence", "refunds arrive soon "),
        ("numbers", "7 "),
    ] {
        let line = |size: usize| piece.repeat(size / piece.len());
        let (short, _) = looked_at(&line(4_000));
        let (long, words) = looked_at(&line(32_000));
        assert!(long <= 9 * short, "{name}: {short} and {long}");
        assert!(long <= 500 * words, "{name}: {long} for {words} words");
        let letters = |which| {
            parts(&line(32_000), which)
                .iter()
                .map(|part| part.len())
                .sum()
        };
        let letters: [usize; 2] = [Which::Telling, Which::ForTitles].map(letters);
        assert!(
            letters.iter().all(|sum| *sum < 500 * 32_000),
            "{name}: {letters:?}"
        );
    }
}

/// Nothing of a line gets out because it is too long for a part.
#[test]
fn a_long_criterion_is_found_without_its_label() {
    for count in [30, 39, 40, 41, 60] {
        let words: Vec<String> = (0..count).map(|n| format!("word{n}")).collect();
        let quote = words.join(" ");
        for line in [
            format!("AC1: {quote}"),
            format!("Then {quote}"),
            format!("Verify {quote}"),
        ] {
            let is_seen = beside(&line, |private| {
                private.count_in(&private.taken_out(&quote)) > 0
                    || !private.taken_out(&quote).contains("word7")
            });
            assert!(is_seen, "{count}: {line}");
        }
    }
}
