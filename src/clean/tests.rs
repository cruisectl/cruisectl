use super::*;

/// Families, keys, flags, hearts and people, as in real titles.
const EMOJI: [&str; 10] = [
    "👨‍👩‍👧‍👦",
    "❤️",
    "❤️‍🔥",
    "🏳️‍🌈",
    "👩🏽‍💻",
    "🤷‍♀️",
    "🐈‍⬛",
    "1️⃣ #️⃣ *️⃣",
    "☎︎ ☎️",
    "🏃‍♀️‍➡️",
];
/// Persian, Sinhala and Malayalam.
const SPELLING: [&str; 3] = ["می‌خواهم", "ශ්‍රී", "ന്‍"];

#[test]
fn what_looks_like_nothing_goes() {
    // All of `Default_Ignorable_Code_Point` in DerivedCoreProperties.txt.
    let ignorable = [
        '\u{ad}'..='\u{ad}',
        '\u{34f}'..='\u{34f}',
        '\u{61c}'..='\u{61c}',
        '\u{115f}'..='\u{1160}',
        '\u{17b4}'..='\u{17b5}',
        '\u{180b}'..='\u{180f}',
        '\u{200b}'..='\u{200f}',
        '\u{202a}'..='\u{202e}',
        '\u{2060}'..='\u{206f}',
        '\u{3164}'..='\u{3164}',
        '\u{fe00}'..='\u{fe0f}',
        '\u{feff}'..='\u{feff}',
        '\u{ffa0}'..='\u{ffa0}',
        '\u{fff0}'..='\u{fff8}',
        '\u{1bca0}'..='\u{1bca3}',
        '\u{1d173}'..='\u{1d17a}',
        '\u{e0000}'..='\u{e0fff}',
    ];
    for c in ignorable.into_iter().flatten() {
        assert_eq!(clean(&format!("a{c}b")), "ab", "{c:?}");
    }
}

#[test]
fn emoji_and_the_spelling_of_all_languages_stay() {
    for text in EMOJI.iter().chain(&SPELLING) {
        assert_eq!(&clean(text), text);
        assert_eq!(&show_hidden(text), text);
        assert!(text.chars().all(can_stay));
    }
}

#[test]
fn a_joiner_or_a_look_without_use_goes() {
    for (text, expected) in [
        ("👩\u{200d}", "👩"),
        ("👩\u{200d}a", "👩a"),
        ("a\u{200d}👩", "a👩"),
        ("👩\u{200d}\u{200d}👧", "👩\u{200d}👧"),
        ("❤\u{fe0f}\u{fe0f}\u{fe0f}", "❤\u{fe0f}"),
        ("1\u{fe0f}", "1"),
        ("世\u{fe0f}", "世"),
        ("می\u{200c}\u{200c}\u{200c}خ", "می\u{200c}خ"),
        ("\u{fe0f}\u{200d}", ""),
    ] {
        assert_eq!(clean(text), expected, "{text:?}");
    }
}

#[test]
fn hidden_characters_can_be_shown_by_their_number() {
    let shown = show_hidden("a\u{202e}b\u{ad}\u{2028}\u{e0041}\tc\n\u{1b}❤️");

    assert_eq!(shown, "a<U+202E>b<U+00AD><U+2028><U+E0041>\tc\n<U+001B>❤️");
}

#[test]
fn only_what_depends_on_others_can_stay_and_go() {
    for c in [
        'a',
        'é',
        '世',
        '\u{fe0f}',
        '\u{200d}',
        '\u{200c}',
        '\u{e0067}',
    ] {
        assert!(can_stay(c), "{c:?}");
    }
    for c in [
        '\n',
        '\u{1b}',
        '\u{2028}',
        '\u{202e}',
        '\u{115f}',
        '\u{e0100}',
        '\u{fe00}',
    ] {
        assert!(!can_stay(c), "{c:?}");
    }
}

#[test]
fn the_start_is_the_one_of_the_whole_text() {
    let texts = [
        "",
        " \r\n\t",
        "one two",
        "\r\n  a\r\nb\r\r\nc\n\rd  e  ",
        "a\r\u{200b}\nb",
        "\u{3000}日本\u{200b}語 e\u{301}\u{202e}x",
        "1\u{fe0f}\u{20e3} ❤\u{fe0f} ❤\u{fe0f}\r\n 👩\u{200d}👧 a\u{200d}b",
        &format!("a{}{} b", FLAGS[0], FLAGS[1]),
    ];
    for text in texts {
        let whole = clean(text);
        let all = whole.trim().chars().count();
        for chars in 0..all + 3 {
            let start = clean_start(text, chars);
            assert!(whole.starts_with(&start), "{start:?} of {whole:?}");
            let count = start.trim().chars().count();
            assert!(count >= chars.min(all), "{chars}: {start:?} of {whole:?}");
        }
        assert_eq!(clean_start(text, usize::MAX), whole);
    }
    assert_eq!(clean_start(&"a".repeat(1000), 10), "a".repeat(10));
    assert_eq!(clean_start(&format!("  {}", "1 2".repeat(99)), 4), "  1 21");
}

/// A user says yes to it, and others see these characters too.
#[test]
fn code_shows_what_is_hidden_and_keeps_its_lines() {
    let code = "a\u{200b}b\u{202e}\r\n\tc\rd\u{1b}[2J\n";
    let shown = "a<U+200B>b<U+202E>\n    c<U+000D>d<U+001B>[2J\n";
    assert_eq!(clean_code(code), shown);
    assert_eq!(clean_code(shown), shown);
}

#[test]
fn a_long_text_is_cut_with_a_mark() {
    // The text, how much of it, and what comes of it: with the mark behind that, and with
    // the mark in it.
    let cases = [
        ("", 3, "", ""),
        ("abc", 3, "abc", "abc"),
        ("abcd", 3, "abc…", "ab…"),
        ("äöü😀", 4, "äöü😀", "äöü😀"),
        ("äöü😀!", 4, "äöü😀…", "äöü…"),
        ("abc", 1, "a…", "…"),
    ];
    for (text, most, behind, within) in cases {
        assert_eq!(cut_after(text, most), behind, "{text}");
        assert_eq!(cut_to(text, most), within, "{text}");
    }
}

#[test]
fn a_mark_of_several_words_counts_too() {
    let mark = " [cut]";
    assert_eq!(cut_with("12345678", 8, mark), ("12345678".into(), false));
    assert_eq!(cut_with("123456789", 8, mark), ("12 [cut]".into(), true));
    // There is always a mark, even without room for it.
    assert_eq!(cut_with("123456789", 3, mark), (mark.into(), true));
}

#[test]
fn what_is_left_of_codes_for_colors_goes() {
    for (text, expected) in [
        ("a\u{1b}[31mb\u{1b}[0m c", "ab c"),
        ("a\u{1b}[1;38:5:9m\u{1b}[Kb\u{1b}(B\u{1b}[m", "ab"),
        // Others can end with the first letter of a word.
        ("\u{1b}[31ghp (B [", "[31ghp (B ["),
    ] {
        assert_eq!(without_colors(&clean(text)), expected);
    }
}

/// A line can be long and full of them.
#[test]
fn hidden_characters_are_named_only_as_far_as_somebody_reads() {
    let many = "\u{200b}".repeat(50_000);
    assert_eq!(name_hidden(&many, 9).expect("names"), "<U+200B>".repeat(2));

    assert_eq!(name_hidden("a\tb\rc", 99).expect("names"), "a\tb<U+000D>c");
    assert_eq!(name_hidden("abcd\u{202e}", 2).expect("names"), "ab");
    assert_eq!(name_hidden("abcd", 2), None);
}

/// Whoever judges a line could take each of them for a usual space.
#[test]
fn blanks_that_only_look_like_a_space_are_named_in_code() {
    let blanks = "\u{a0}\u{1680}\u{2000}\u{2003}\u{200a}\u{202f}\u{205f}\u{2800}\u{3000}";
    for blank in blanks.chars() {
        let named = name_hidden(&format!("a{blank}== b"), 99);
        let expected = format!("a<U+{:04X}>== b", u32::from(blank));
        assert_eq!(named, Some(expected));
    }
    assert_eq!(name_hidden("\ta  b ", 99), None);
}

/// A joiner there has nothing to join any more, and would get lost on the screen.
#[test]
fn what_stands_behind_a_name_is_named_too() {
    for (line, expected) in [
        ("👩\u{200b}\u{200d}👧", "👩<U+200B><U+200D>👧"),
        ("❤\u{200b}\u{fe0f}x", "❤<U+200B><U+FE0F>x"),
        (
            "\u{628}\u{202e}\u{200c}\u{628}",
            "\u{628}<U+202E><U+200C>\u{628}",
        ),
        ("👩\u{200d}\u{200b}👧", "👩<U+200D><U+200B>👧"),
        ("👩\u{a0}\u{fe0f}", "👩<U+00A0><U+FE0F>"),
    ] {
        let named = name_hidden(line, 99).expect("names");
        assert_eq!(named, expected);
        assert_eq!(clean(&named), named, "nothing is lost behind it");
        assert_eq!(clean(&show_hidden(line)), show_hidden(line));
    }
}

#[test]
fn only_what_can_mislead_has_a_name_in_a_comment() {
    let named = |text: &str| name_misleading(text, |_| false);
    for (text, expected) in [
        ("a\u{202e}b\u{2066}c\u{2069}", "a<U+202E>b<U+2066>c<U+2069>"),
        ("\u{1b}[31ma\u{7}\u{9b}m", "<U+001B>[31ma<U+0007><U+009B>m"),
        // Letters that nobody sees, and looks that can hold a text.
        ("a\u{e0041}\u{e0001}", "a<U+E0041><U+E0001>"),
        ("a\u{fe01}\u{e0101}\u{fe0f}", "a<U+FE01><U+E0101><U+FE0F>"),
        // The others go.
        (
            "\u{7}@\u{200b}lena\u{ad} \u{200f}a\u{fe01}",
            "<U+0007>@lena a",
        ),
        ("\u{7}a\tb\u{2028}c\rd\u{a0}e", "<U+0007>a\tb c d\u{a0}e"),
        // What stays depends on what stands before it then.
        ("\u{7}👩\u{200b}\u{200d}💻", "<U+0007>👩\u{200d}💻"),
    ] {
        assert_eq!(named(text).as_deref(), Some(expected), "{text:?}");
        let shown = clean(expected).replace(' ', "");
        assert_eq!(shown, expected.replace([' ', '\t'], ""), "{text:?}");
    }
    for text in [
        "a\u{200b}b\u{fe01}",
        "👩\u{200d}💻 ❤️",
        "می\u{200c}خواهم",
        FLAGS[0],
        "<U+202E>",
        "a\u{a0}b",
    ] {
        assert_eq!(named(text), None, "{text:?}");
    }
}

#[test]
fn every_hidden_character_has_a_name_in_the_code_of_a_comment() {
    let text = "\u{200b}a\u{200b}b\u{a0}\tc\r\u{fe01}";
    let named = name_misleading(text, |at| at >= 4);
    assert_eq!(
        named.as_deref(),
        Some("a<U+200B>b<U+00A0>\tc<U+000D><U+FE01>")
    );
    assert_eq!(name_misleading("👩\u{200d}💻\ta", |_| true), None);
}

/// A text of printable ASCII takes a shorter way, and one more letter makes it take the long
/// one.
#[test]
fn a_text_with_only_ascii_is_cleaned_like_any_other() {
    for c in '\0'..='\u{7f}' {
        for text in [format!("{c}"), format!("a{c}b"), format!("\r{c}")] {
            assert_eq!(clean(&text) + "é", clean(&format!("{text}é")), "{text:?}");
        }
    }
}
