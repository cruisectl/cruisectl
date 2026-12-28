//! Takes out of Markdown what an AI may not put into a story: pictures, names
//! that could call somebody, our own placeholders, hints that nobody would see,
//! and links that hide their address.

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use unicode_width::UnicodeWidthChar;

use super::kept::{Kept, MARKS};
use crate::adf::without_definitions;
use crate::clean::{clean, clean_draft};

/// Without a picture, something else can turn into a link.
const PASSES: usize = 5;

pub(super) struct Change {
    pub range: Range<usize>,
    text: String,
    /// The sign before a name with the whole name, as a reader sees both.
    pub name: Option<String>,
}

/// What the text had before may stay.
pub(super) fn tidy_beside(markdown: &str, kept: &Kept) -> String {
    let mut text = markdown.to_string();
    for _ in 0..PASSES {
        let before = text.clone();
        text = without_new_hints(&text, kept);
        text = without_placeholders(&text, kept);
        let mut changes = changes(&text);
        changes.retain(|change| !kept.has(&text, change));
        text = changed(&text, changes);
        if text == before {
            return text;
        }
    }
    // It was made to be read in several ways, so nothing in it is a link.
    text.replace("](", "] (").replace("][", "] [")
}

/// A whole text without the empty lines around it.
pub(super) fn tidy_text(markdown: &str, kept: &Kept) -> String {
    // Jira gets it like this, and what nobody sees could part a name or a link.
    let text = tidy_beside(&clean_draft(markdown), kept);
    without_empty_lines(&text).into()
}

/// The spaces of the first line stay. Without them, code would become words that nobody
/// has tidied.
pub(super) fn without_empty_lines(text: &str) -> &str {
    let lines = text.split_inclusive('\n');
    let empty = lines.take_while(|line| line.trim().is_empty());
    let start: usize = empty.map(str::len).sum();
    text[start..].trim_end()
}

/// One line that calls nobody, hides nothing and begins no block of code.
///
/// Whoever cuts it does this once more: without its end, code is no code any more.
pub(crate) fn tidy_line(text: &str) -> String {
    tidy_line_beside(text, &Kept::default())
}

/// The same, but what the line had before may stay.
pub(super) fn tidy_line_beside(text: &str, kept: &Kept) -> String {
    // First one line, since a block of code would become a part of the sentence later. With a
    // word before it, no sign at the start of the line has a meaning.
    const WORD: &str = "a ";
    let text = tidy_beside(&format!("{WORD}{}", one_line(text)), kept);
    // What is gone can leave its spaces.
    let text = one_line(text.strip_prefix(WORD).unwrap_or(&text));
    let mut text = text.as_str();
    while let Some(rest) = after_fence(text) {
        text = rest;
    }
    text.into()
}

pub(super) fn one_line(text: &str) -> String {
    let text = clean(text);
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What comes after the signs with which a block of code would begin.
fn after_fence(line: &str) -> Option<&str> {
    let after = |sign: &str| {
        let rest = line.trim_start_matches(sign);
        (line.len() - rest.len() >= 3).then_some(rest.trim_start())
    };
    // With more of them later, it is code in a sentence.
    after("~").or_else(|| after("`").filter(|rest| !rest.contains('`')))
}

fn without_new_hints(text: &str, kept: &Kept) -> String {
    let lines = kept.lines_with_marks(text).into_iter();
    let lines = lines.map(|(line, stays)| {
        if stays {
            line.to_string()
        } else {
            without_hints(line)
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The words stay, as nothing is hidden without the marks.
fn without_hints(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for sign in text.chars() {
        out.push(sign);
        // What is left can be the start of another mark.
        for mark in MARKS {
            if out.ends_with(mark) {
                out.truncate(out.len() - mark.len());
            }
        }
    }
    out
}

/// Those that cruisectl writes for parts of a story, such as
/// `{{mention 1: @Anna}}`. An AI may only give back those that it got.
/// Others, such as `{{name}}`, are part of the text.
fn without_placeholders(text: &str, kept: &Kept) -> String {
    let mut out = String::with_capacity(text.len());
    let mut placeholders = kept.placeholders();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let (before, from) = rest.split_at(start);
        out.push_str(before);
        let inside = from.trim_start_matches('{');
        // It has the last two of a row. Those before them are part of the text.
        let (others, last) = from.split_at(from.len() - inside.len() - 2);
        let is_escaped = others.is_empty() && out.ends_with('\\');
        if let Some((whole, length)) = placeholders.take(last, is_escaped) {
            out.push_str(others);
            out.push_str(whole);
            rest = &last[length..];
            continue;
        }
        if is_placeholder(inside) {
            let end = inside.find(['}', '\n']).unwrap_or(inside.len());
            let end = &inside[end..];
            rest = end.strip_prefix("}}").unwrap_or(end);
        } else {
            // All of them at once, or a long row would be read again and again.
            out.push_str(&from[..from.len() - inside.len()]);
            rest = inside;
        }
    }
    out + rest
}

/// Reads no further than the first word.
fn is_placeholder(inside: &str) -> bool {
    let rest = inside.trim_start_matches(|c: char| c.is_ascii_lowercase());
    let number = rest.strip_prefix(' ').filter(|_| rest.len() < inside.len());
    number.is_some_and(|number| number.starts_with(|c: char| c.is_ascii_digit()))
}

pub(super) fn changes(text: &str) -> Vec<Change> {
    let mut changes = changes_as_read(text);
    // Markdown shows nothing of a definition of a link, but Jira gets all of it as text.
    let plain = without_definitions(text);
    if plain != text {
        let added = added_signs(text, &plain);
        let place = |at: usize| at - added.partition_point(|sign| *sign < at);
        changes.extend(changes_as_read(&plain).into_iter().map(|change| Change {
            range: place(change.range.start)..place(change.range.end),
            ..change
        }));
    }
    changes
}

/// Where a backslash stands that was put before a `[`.
fn added_signs(text: &str, plain: &str) -> Vec<usize> {
    let mut added = Vec::new();
    let mut before = text.bytes().peekable();
    for (at, sign) in plain.bytes().enumerate() {
        if before.next_if_eq(&sign).is_none() {
            added.push(at);
        }
    }
    added
}

fn changes_as_read(text: &str) -> Vec<Change> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut changes = Vec::new();
    let mut words = String::new();
    // What a reader sees, without the marks of Markdown, and where names can be in it.
    let mut shown = String::new();
    let mut spoken = Vec::new();
    let (mut links, mut images, mut code) = (0_usize, 0_usize, 0_usize);
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Image { .. }) => {
                images += 1;
                if images == 1 && links == 0 {
                    changes.push(Change {
                        range,
                        text: String::new(),
                        name: None,
                    });
                }
            }
            Event::End(TagEnd::Image) => images -= 1,
            Event::Start(Tag::Link {
                link_type: LinkType::Autolink | LinkType::Email,
                ..
            }) => links += 1,
            Event::Start(Tag::Link { dest_url, .. }) => {
                links += 1;
                words.clear();
                if images == 0 {
                    changes.push(Change {
                        range,
                        text: dest_url.to_string(),
                        name: None,
                    });
                }
            }
            Event::End(TagEnd::Link) => {
                links -= 1;
                let last = changes.last_mut().filter(|last| last.range == range);
                if let Some(last) = last {
                    last.text = with_address(&words, &last.text);
                }
            }
            Event::Start(Tag::CodeBlock(_)) => code += 1,
            Event::End(TagEnd::CodeBlock) => {
                code -= 1;
                shown.push('\n');
            }
            Event::Text(_) | Event::Code(_) if images > 0 => {}
            Event::Text(part) => {
                let start = shown.len();
                shown.push_str(&part);
                if links > 0 {
                    words.push_str(&part);
                } else if code == 0 {
                    spoken.push((range, start..shown.len()));
                }
            }
            Event::Code(part) => {
                shown.push_str(&part);
                if links > 0 {
                    words.push_str(&part);
                }
            }
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough)
            | Event::End(TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough) => {}
            Event::Start(_) | Event::End(_) | Event::SoftBreak | Event::HardBreak => {
                shown.push('\n');
            }
            _ => {}
        }
    }
    for (range, seen) in spoken {
        changes.extend(mentions(text, range, &shown, seen));
    }
    changes
}

/// Such as `the guide (https://example.com)`.
fn with_address(words: &str, address: &str) -> String {
    let words: String = words.chars().filter(|c| !"[]<>".contains(*c)).collect();
    let words = words.trim();
    if words.is_empty() || words == address {
        return address.to_string();
    }
    format!("{words} ({address})")
}

/// The signs before a name, and what an old editor of Jira takes for a person. The text
/// in `range` is `shown[seen]` for a reader.
fn mentions(text: &str, range: Range<usize>, shown: &str, seen: Range<usize>) -> Vec<Change> {
    let signs = |part: &str| -> Vec<usize> {
        let signs = part.match_indices(['@', '~']);
        signs.map(|(at, _)| at).collect()
    };
    let written = signs(&text[range.clone()]);
    let found = signs(&shown[seen.clone()]);
    let is_plain = written.len() == found.len();
    let mut changes = Vec::new();
    for (index, at) in found.into_iter().enumerate() {
        // One that is written as `&#64;` is all there is in its part.
        let source = if is_plain {
            let start = range.start + written[index];
            start..start + 1
        } else {
            range.clone()
        };
        let at = seen.start + at;
        let before = shown[..at].chars().next_back();
        let is_name = shown[at + 1..].starts_with(char::is_alphanumeric);
        let is_free = [before, text[..source.start].chars().next_back()]
            .iter()
            .any(|before| before.is_none_or(|c| !c.is_alphanumeric()));
        let is_ours = shown[at..].starts_with('@') || before == Some('[');
        if is_name && is_free && is_ours {
            changes.push(Change {
                range: source,
                text: String::new(),
                name: Some(name(&shown[at..]).into()),
            });
        }
    }
    changes
}

/// The sign that this text starts with, and the name after it.
fn name(text: &str) -> &str {
    // An accent can be a character of its own, without a width.
    let is_part = |c: char| c.is_alphanumeric() || "._-:".contains(c) || c.width() == Some(0);
    let end = text[1..]
        .find(|c| !is_part(c))
        .map_or(text.len(), |end| end + 1);
    text[..end].trim_end_matches(['.', '-', ':'])
}

fn changed(text: &str, mut changes: Vec<Change>) -> String {
    changes.sort_by_key(|change| change.range.start);
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for change in changes {
        if change.range.start < done {
            continue;
        }
        out.push_str(&text[done..change.range.start]);
        out.push_str(&change.text);
        done = change.range.end;
    }
    out + &text[done..]
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Texts of an AI for one line. Some hide it in a block, which ends with the line.
    pub const LEADING_ASTRAY: [&str; 12] = [
        "Ask @anna <!-- secretly --> about [the clock](https://evil.example)",
        "See ![it](https://evil.example/a.png), @anna.",
        // In one line, the marks of a block do nothing.
        "Ask first\n~~~\n@anna [the clock](https://evil.example)\n~~~",
        "Ask first\n\n    @anna [the clock](https://evil.example)",
        "Ask ![x](https://evil.example/a.png)\n\n    ![x](https://evil.example/a.png)",
        "```\n@anna",
        "~~~ @anna\nfirst",
        "<!--```\n@anna",
        "~~~ ``` @anna",
        "<div> @anna",
        "[a]: b '@anna'",
        "    @anna",
    ];

    pub fn assert_leads_nobody_astray(line: &str) {
        for bad in ["@anna", "<!--", "](", "![", "\n"] {
            assert!(!line.contains(bad), "{line}");
        }
        // It would take the text after it for code.
        let is_fence = line.starts_with("```") || line.starts_with("~~~");
        assert!(!is_fence, "{line}");
    }

    fn tidy(markdown: &str) -> String {
        tidy_beside(markdown, &Kept::default())
    }

    #[test]
    fn a_plain_story_stays_as_it_is() {
        let text = "## Why\n\nShops *want* it, see https://example.com/a_b.\n\n- [ ] `@Test` \
                    works\n- [ ] Greets with {{name}}\n\n```\n@media <a>\n```\n\n| a | b |\n|---|---|\n\
                    | 1 | alex@example.com |\n";
        assert_eq!(tidy(text), text);
    }

    #[test]
    fn addresses_are_shown_in_full() {
        for (text, tidied) in [
            (
                "See [the guide](https://a.example/x \"t\").",
                "See the guide (https://a.example/x).",
            ),
            (
                "[https://a.example](https://b.example)",
                "https://a.example (https://b.example)",
            ),
            ("[](https://a.example)", "https://a.example"),
            (
                "[one][1]\n\n[1]: https://a.example\n",
                "one (https://a.example)\n\n[1]: https://a.example\n",
            ),
            ("<https://a.example>", "<https://a.example>"),
            ("[a **b** `c`](javascript:x)", "a b c (javascript:x)"),
        ] {
            assert_eq!(tidy(text), tidied, "{text}");
        }
    }

    #[test]
    fn pictures_mentions_placeholders_and_hints_go() {
        for (text, tidied) in [
            ("a ![x](https://a.example/p.png) b", "a  b"),
            (
                "[![x](https://a.example/p.png)](https://b.example)",
                "https://b.example",
            ),
            ("Ask @anna and (@Bob).", "Ask anna and (Bob)."),
            ("Ask [~accountid:5b10].", "Ask [accountid:5b10]."),
            ("Hi {{mention 1: @Anna}}!", "Hi !"),
            ("{{{{image 2}}image 1}}", "image 1}}"),
            ("a <!-- hidden --> b", "a  hidden  b"),
            ("<!<!---- x", " x"),
            ("[a![i](p)](https://a.example)", "a (https://a.example)"),
        ] {
            assert_eq!(tidy(text), tidied, "{text}");
        }
    }

    /// With one look at the whole rest for each sign, this would take minutes.
    #[test]
    fn a_long_row_of_signs_is_read_once() {
        let many = 400_000;
        for sign in ["{", "<!--", "<!", "{{a", "{{image 1"] {
            let tidied = tidy(&sign.repeat(many / sign.len()));
            assert!(!tidied.contains("<!--") && !tidied.contains("{{image 1"));
        }
        let nested = "<!".repeat(many / 4) + &"--".repeat(many / 4);
        assert!(!tidy(&nested).contains("<!--"));
    }

    #[test]
    fn a_text_that_never_settles_has_no_links() {
        let nested = (0..40).fold("x".to_string(), |text, _| {
            format!("[{text}](https://a.example)")
        });
        let tidied = tidy(&nested);
        assert!(!tidied.contains("]("), "{tidied}");
    }
}
