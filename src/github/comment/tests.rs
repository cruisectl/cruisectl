use std::time::{Duration, Instant};

use fastrand::Rng;
use pulldown_cmark::TagEnd;

use super::*;
use crate::domain::LogLine;

const NAME: &str = "<U+200B>";

/// Which lines have a name for the hidden character in `x\u{200b}y`.
fn named_lines(text: &str) -> Vec<bool> {
    let shown = CommentText::of(text);
    let named = shown.named.as_deref().unwrap_or(&shown.text);
    named.split('\n').map(|line| line.contains(NAME)).collect()
}

fn last_has_name(text: &str) -> bool {
    named_lines(text).last() == Some(&true)
}

#[test]
fn a_usual_comment_has_no_names() {
    for text in [
        "",
        "Fine **so**.\r\n```\r\n\ta 👩\u{200d}💻\r\n```\r\n",
        "@\u{200b}lena",
    ] {
        assert_eq!(CommentText::of(text).named, None, "{text:?}");
    }
    assert_eq!(CommentText::of("@\u{200b}lena").text, "@lena");
}

#[test]
fn only_what_can_mislead_has_a_name_beside_code() {
    let text = "Hi @\u{200b}lena\u{202e}, take `a\u{200b}`\n\u{200b}```\u{200b}";
    let shown = CommentText::of(text);
    assert_eq!(shown.text, "Hi @lena, take `a`\n```");
    let named = "Hi @lena<U+202E>, take `a<U+200B>`\n<U+200B>```<U+200B>";
    assert_eq!(shown.named.as_deref(), Some(named));
}

/// The names are for the eyes. Whoever else gets the text gets it as before.
#[test]
fn the_text_itself_has_no_names() {
    let text = "a\u{202e}b\r\n```suggestion\r\nc\u{a0}d\u{200b}\r\n```";
    let shown = CommentText::of(text);
    assert_eq!(shown.text, "ab \n```suggestion \nc\u{a0}d \n```");
    let named = "a<U+202E>b\n```suggestion \nc<U+00A0>d<U+200B>\n```";
    assert_eq!(shown.named.as_deref(), Some(named));
}

#[test]
fn every_hidden_sign_has_a_name_in_what_is_code_on_github() {
    for before in [
        "```",
        "```rust",
        "  ~~~ a`b",
        "> ```\n> ",
        "```\r",
        "- ```",
        "1. ```sh",
        // A quoted mark doesn't end the block, and neither do others.
        "```suggestion\n> ```",
        "````\nb\n```",
        "```\nb\n~~~",
        "```\nb\n``` c",
        // The quote ends its block, and then another one starts.
        "> ```\n> a\n\n```",
        "<!--\n```\n-->\n\n```",
        "<pre>",
        // Each lone return ends a line on GitHub.
        "a\r```\r```\r```",
    ] {
        let start = if before.starts_with(['-', '1']) {
            "   "
        } else {
            ""
        };
        let before = match before.strip_suffix("> ") {
            Some(before) => format!("{before}> "),
            None => format!("{before}\n{start}"),
        };
        assert!(last_has_name(&format!("{before}x\u{200b}y")), "{before:?}");
    }
    // Without a mark, the spaces make it code.
    assert!(last_has_name("a\n\n    x\u{200b}y"));
    assert!(last_has_name("a[^1]\n\n[^1]: ```\n    x\u{200b}y"));
    // The tag can't be told from one that makes code.
    for line in [
        "a <code>x\u{200b}y</code> b",
        "x\u{200b}y `a` <i>b",
        "a <i>b `a` `a` x\u{200b}y",
    ] {
        assert!(last_has_name(line), "{line:?}");
    }
    assert!(last_has_name("a\r```suggestion\rx\u{200b}y\r```"));
}

#[test]
fn words_behind_code_are_words_again() {
    for before in [
        "a",
        "```a```",
        "``",
        "```\nb\n```",
        "```\nb\n````  ",
        "```\r\nb\r\n```\r",
        "- ```\n  b\n  ```\n",
        "> ```\n> b\n",
    ] {
        let text = format!("{before}\nx\u{200b}y");
        assert!(!last_has_name(&text), "{before:?}");
    }
}

/// We take less for a mark than GitHub does, or more.
#[test]
fn every_hidden_sign_has_a_name_in_what_we_show_as_a_suggestion() {
    let block = "x\u{200b}y\n```";
    for before in ["> ```\n```suggestion", "    ```suggestion"] {
        let lines = named_lines(&format!("a\n{before}\n{block}"));
        assert_eq!(lines[lines.len() - 2..], [true, false], "{before:?}");
    }
    // With its name, the first line is no mark for us either, so it's all in words.
    for start in [
        "`\u{200b}``suggestion",
        "\u{a0}```suggestion",
        "\u{200b}```suggestion",
    ] {
        let shown = CommentText::of(&format!("{start}\n{block}")).named;
        let named = shown.expect("a name");
        assert!(
            named.starts_with("<U+") || named.starts_with("`<U+"),
            "{named}"
        );
        assert!(suggestions(&named).is_empty(), "{named}");
    }
}

#[test]
fn a_comment_is_not_too_long_with_its_names() {
    let named = |text: &str| CommentText::of(text).named.expect("names");
    assert_eq!(named("```\n\tc\rd\u{7}"), "```\n    c<U+000D>d<U+0007>");
    assert_eq!(named("a\rb\tc\u{7}"), "a b    c<U+0007>");
    let long = named(&format!("```\n{}", "\u{202e}".repeat(20_000)));
    assert!(
        long.chars().count() < 4_100 && long.ends_with(LogLine::CUT),
        "{long}"
    );
    let shown = CommentText::of(&"a\u{7}\n".repeat(200));
    let named = shown.named.expect("names");
    assert_eq!(named.lines().count(), MAX_TEXT_LINES);
    assert_eq!(shown.text.lines().count(), MAX_TEXT_LINES);
    assert!(shown.is_cut);
}

#[test]
fn much_code_in_a_comment_takes_no_long_time() {
    let line = "`\u{200b}` ".repeat(1_000) + "\n";
    for text in [
        format!("\u{202e}{}", "`a` ".repeat(16_000)),
        line.repeat(100),
        format!("\u{202e}{}", "<b>a".repeat(16_000)),
    ] {
        let start = Instant::now();
        assert!(CommentText::of(&text).named.is_some());
        let took = start.elapsed();
        assert!(took < Duration::from_secs(5), "{took:?}");
    }
}

/// The numbers of the lines that GitHub shows as code, in a text whose lines have one.
fn numbers_in_code(markdown: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut is_code = false;
    let options = Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES;
    for event in Parser::new_ext(markdown, options) {
        let text = match event {
            Event::Start(Tag::CodeBlock(_)) => {
                is_code = true;
                continue;
            }
            Event::End(TagEnd::CodeBlock) => {
                is_code = false;
                continue;
            }
            Event::Text(text) if is_code => text,
            Event::Code(text) => text,
            _ => continue,
        };
        let after = text.split("\u{200b}").skip(1);
        let digits = after.map(|text| text.chars().take_while(char::is_ascii_digit).collect());
        found.extend(digits.filter_map(|digits: String| digits.parse::<usize>().ok()));
    }
    found
}

/// However the marks stand, no line of code is without its names.
#[test]
fn no_mix_of_marks_hides_a_sign_in_code() {
    const STARTS: &[&str] = &[
        "", "", "", "> ", "- ", "1. ", "  ", "    ", "\t", "\u{200b}", "\u{a0}", "<!--", "-->",
        "<pre>", "`", "[^1]: ",
    ];
    const MARKS: &[&str] = &["```", "```", "````", "~~~", "```suggestion", "`` `", ""];
    let mut random = Rng::with_seed(0x5eed);
    let (mut of_github, mut of_ours) = (0, 0);
    for _ in 0..20_000 {
        let count = random.usize(1..9);
        let mut line = |number: usize| {
            let start = *random.choice(STARTS).expect("starts");
            if random.bool() {
                format!("{start}{}", random.choice(MARKS).expect("marks"))
            } else {
                format!("{start}x\u{200b}{number}.")
            }
        };
        let lines: Vec<String> = (0..count).map(&mut line).collect();
        let text = lines.join("\n");
        let shown = CommentText::of(&text);
        let named = shown.named.as_deref().unwrap_or(&shown.text);
        let named: Vec<&str> = named.split('\n').collect();
        for number in numbers_in_code(&text) {
            of_github += 1;
            let name = format!("x{NAME}{number}.");
            assert!(named[number].contains(&name), "{text:?}\n{named:?}");
        }
        for number in suggestions(&named.join("\n")).into_iter().flatten() {
            of_ours += 1;
            let has_all = !lines[number].contains('\u{200b}') || named[number].contains(NAME);
            assert!(has_all, "{text:?}\n{named:?}");
        }
    }
    assert!(
        of_github > 1_000 && of_ours > 1_000,
        "{of_github} {of_ours}"
    );
}
