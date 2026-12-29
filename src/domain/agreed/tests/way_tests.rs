use super::*;
use crate::domain::proof::Target;
use crate::domain::review::LONGEST_WORDS;

#[test]
fn a_check_has_words_in_one_clean_line() {
    let way = Way::look(" the\n\u{1b}[31mblue \u{202e}button ").expect("a check");
    assert_eq!(way, look("the [31mblue button"));
    for nothing in ["", " \n", "\u{200b}", "…"] {
        assert_eq!(Way::test(nothing, None), Err(NoWay::NoWords), "{nothing:?}");
        assert_eq!(Way::run(nothing), Err(NoWay::NoWords), "{nothing:?}");
        assert_eq!(Way::look(nothing), Err(NoWay::NoWords), "{nothing:?}");
    }
}

/// Nobody could tell what a cut one leaves out.
#[test]
fn a_check_that_is_too_long_is_never_cut() {
    let longest = "ä".repeat(LONGEST_WORDS);
    let long = format!("{longest}x");
    assert!(Way::look(&format!(" {longest}\n")).is_ok());
    assert_eq!(Way::look(&long), Err(NoWay::TooLong));
    assert_eq!(Way::run(&long), Err(NoWay::TooLong));
    assert_eq!(Way::test(&long, None), Err(NoWay::TooLong));
    assert_eq!(Way::test("pays", Some(&long)), Err(NoWay::TooLong));
    // It may end like one that was cut.
    assert!(Way::look("the list, the page…").is_ok());
}

#[test]
fn the_user_can_leave_open_where_a_test_will_be() {
    let open = Way::Test {
        shows: words("pays"),
        path: None,
    };
    for path in [None, Some(""), Some(" ")] {
        assert_eq!(Way::test("pays", path).as_ref(), Ok(&open), "{path:?}");
    }
}

#[test]
fn only_the_agreed_kind_of_proof_shows_a_criterion() {
    let text = || String::from("tests/pay.rs");
    let a_test = Target::Test {
        path: text(),
        name: text(),
    };
    let change = Target::Change {
        path: text(),
        line: 1,
    };
    let check = Target::Check { name: text() };
    let shown = |way: &Way| [&a_test, &change, &check].map(|proof| way.is_shown_by(proof));
    assert_eq!(shown(&test("pays")), [true, false, false]);
    assert_eq!(shown(&run("Tests")), [false, false, true]);
    // The user has to look, whatever an agent names.
    assert_eq!(shown(&look("the button")), [false, false, false]);
}

#[test]
fn an_error_says_what_the_user_can_do() {
    let limit = NoWay::TooLong.to_string().replace(',', "");
    assert!(limit.contains(&LONGEST_WORDS.to_string()), "{limit}");
    assert_eq!(NoWay::NoWords.to_string(), "Say how to check it.");
}

/// A message from a window is read as it comes, and another program can have written it.
#[test]
fn a_check_from_a_message_is_as_strict_as_a_new_one() {
    let raw = |text: &str| -> Way {
        let json = serde_json::json!({ "Test": { "shows": "pays", "path": text } });
        serde_json::from_value(json).expect("a check")
    };
    let hide = |text: &str| text.replace("hunter2", "***");
    let clean = Way::test("pays", Some("src/***.rs"));
    assert_eq!(raw("src/hunter2.rs").anew(hide), clean);
    // A sign that nobody sees must not keep a login from being found.
    assert_eq!(raw("src/hun\u{200b}ter2.rs").anew(hide), clean);
    assert_eq!(raw("\u{1b}").anew(hide), Way::test("pays", None));
    let long = "x".repeat(LONGEST_WORDS + 1);
    assert_eq!(raw(&long).anew(hide), Err(NoWay::TooLong));

    for way in [test("pays"), run("hunter2"), look("hunter2")] {
        assert_eq!(way.anew(str::to_owned), Ok(way.clone()));
    }
    assert_eq!(run("hunter2").anew(hide), Way::run("***"));
    assert_eq!(look("hunter2").anew(hide), Way::look("***"));
    for (kind, text) in [("Run", "name"), ("Look", "at")] {
        let json = serde_json::json!({ kind: { text: " " } });
        let nothing: Way = serde_json::from_value(json).expect("a check");
        assert_eq!(nothing.anew(hide), Err(NoWay::NoWords), "{kind}");
    }
}
