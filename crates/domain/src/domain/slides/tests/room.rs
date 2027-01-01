use super::super::room::{FittingList, SlideRoom, shortened};

fn all(texts: &[&str]) -> Vec<String> {
    texts.iter().map(ToString::to_string).collect()
}

/// On an empty slide.
fn listed(entries: &[String], most: usize) -> FittingList {
    let mut room = SlideRoom::WHOLE;
    room.take_list(entries, most)
}

/// So many words of nine letters, of which four fit in a line.
fn words(count: usize) -> String {
    vec!["wonderful"; count].join(" ")
}

#[test]
fn a_slide_has_room_for_seven_short_lines() {
    let mut room = SlideRoom::WHOLE;
    let fitting = (0..20).take_while(|_| room.take("Pay by card")).count();
    assert_eq!(fitting, 7);
}

#[test]
fn a_long_text_needs_the_lines_that_its_words_take() {
    let fits_twice = |text: &str| {
        let mut room = SlideRoom::WHOLE;
        room.take(text) && room.take(text)
    };
    assert!(fits_twice(&words(16)));
    assert!(!fits_twice(&words(17)));
    // A word longer than a line is broken.
    assert!(fits_twice(&"x".repeat(4 * 48)));
    assert!(!fits_twice(&"x".repeat(4 * 48 + 1)));
    // An address is broken after its signs, so its lines aren't full: five parts for each.
    assert!(fits_twice(&"payments/".repeat(4 * 5)));
    assert!(!fits_twice(&"payments/".repeat(4 * 5 + 1)));
    assert!(fits_twice(&"payments-".repeat(4 * 5)));
    assert!(!fits_twice(&"payments-".repeat(4 * 5 + 1)));
    // It starts on a new line.
    assert!(fits_twice(&format!("See {}", "payments/".repeat(3 * 5))));
    assert!(!fits_twice(&format!(
        "See {}",
        "payments/".repeat(3 * 5 + 1)
    )));
    // These letters are twice as wide.
    assert!(fits_twice(&"字".repeat(2 * 48)));
    assert!(!fits_twice(&"字".repeat(2 * 48 + 1)));
}

#[test]
fn a_text_that_is_too_long_is_cut_after_a_word() {
    assert_eq!(shortened("Pay by card", 11), "Pay by card");
    assert_eq!(shortened("Pay by card", 10), "Pay by…");
    assert_eq!(shortened("Pay by card", 7), "Pay by…");
    assert_eq!(shortened("Pay by card", 6), "Pay…");
    assert_eq!(shortened("Paying", 4), "Pay…");
    assert_eq!(shortened("Customers pay by card", 14), "Customers pay…");
    // The user wrote this one.
    assert_eq!(shortened("Pay by card…", 12), "Pay by card…");
}

/// Such as an address, or a text in a language that writes no spaces.
#[test]
fn a_text_that_would_lose_too_much_is_cut_in_a_word() {
    let address = "See https://shop.example/a/long/way/to/the/page";
    assert_eq!(shortened(address, 20), "See https://shop.ex…");
    assert_eq!(
        shortened("iPhone 決済カードで支払いができる", 21),
        "iPhone 決済カードで…"
    );
    // Half of it is enough.
    assert_eq!(shortened("Pay by wonderful cards", 12), "Pay by…");
    assert_eq!(shortened("Pay by wonderful cards", 13), "Pay by wonde…");

    let mut room = SlideRoom::WHOLE;
    let start = room.take_start(&format!("For {}", "字".repeat(99)), 2);
    assert_eq!(start, Some(format!("For {}…", "字".repeat(23))));
}

#[test]
fn a_text_that_fills_its_lines_is_whole() {
    let line = "x".repeat(48);
    let text = format!("{line} {line}");
    let mut room = SlideRoom::WHOLE;
    assert_eq!(room.take_start(&text, 2), Some(text));
}

#[test]
fn the_start_of_a_text_takes_only_the_lines_it_may() {
    let mut room = SlideRoom::WHOLE;
    assert_eq!(room.take_start(&words(8), 2), Some(words(8)));
    assert_eq!(room.take_start(&words(9), 2), Some(words(8) + "…"));
    // Four lines and a half are left.
    let rest = room.take_start(&words(99), usize::MAX);
    assert_eq!(rest, Some(words(16) + "…"));
    assert_eq!(room.take_start("Pay", usize::MAX), None);
}

#[test]
fn a_list_leaves_room_to_say_that_there_is_more() {
    let seven = all(&["Pay by card"; 7]);
    let list = listed(&seven, usize::MAX);
    assert_eq!((list.shown.len(), list.whole, list.hidden), (7, 7, 0));

    let eight = all(&["Pay by card"; 8]);
    let list = listed(&eight, usize::MAX);
    assert_eq!((list.shown.len(), list.whole, list.hidden), (6, 6, 2));

    let list = listed(&eight, 3);
    assert_eq!((list.shown.len(), list.whole, list.hidden), (3, 3, 5));
}

#[test]
fn an_entry_that_is_too_long_for_a_slide_is_there_in_part() {
    let only = listed(&[words(99)], usize::MAX);
    assert_eq!(only.shown, [words(32) + "…"]);
    assert_eq!((only.whole, only.hidden), (0, 0));

    let first = listed(&[words(99), "Pay".into()], usize::MAX);
    assert_eq!(first.shown, [words(28) + "…"]);
    assert_eq!((first.whole, first.hidden), (0, 1));

    let none = listed(&[], usize::MAX);
    assert_eq!((none.shown.len(), none.hidden), (0, 0));
}
