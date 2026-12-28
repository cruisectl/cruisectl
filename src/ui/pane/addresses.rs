//! Addresses of the web that a program wrote as text, without a link behind them.

use std::ops::Range;

use crate::terminal::web_address;

const SCHEMES: [&str; 2] = ["https://", "http://"];
/// At the end they belong to the sentence, or to the signs around the address.
const NOT_LAST: [char; 8] = ['.', ',', ';', ':', '!', '?', '\'', '*'];

/// Where they are in the text, and in the form of a browser.
pub fn addresses(text: &str) -> Vec<(Range<usize>, String)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = next_scheme(text, from) {
        let written = written(&text[start..]);
        let range = start..start + written.len();
        let is_inside_of_a_word = text[..start].ends_with(char::is_alphanumeric);
        let address = web_address(written).filter(|_| !is_inside_of_a_word);
        // One can be a part of another, as in the addresses of an archive.
        from = range.end.max(start + 1);
        found.extend(address.map(|address| (range, address)));
    }
    found
}

fn next_scheme(text: &str, from: usize) -> Option<usize> {
    let rest = &text[from..];
    let starts = SCHEMES.iter().filter_map(|scheme| rest.find(scheme));
    starts.min().map(|start| from + start)
}

/// The address at the start of the text. A bracket is only a part of it if it opened
/// there too.
fn written(text: &str) -> &str {
    let mut open = Vec::new();
    let is_over = |c: char| {
        match c {
            '(' => open.push(')'),
            '[' => open.push(']'),
            ')' | ']' => return open.pop() != Some(c),
            _ => {}
        }
        let is_usual = c.is_ascii_graphic() || c.is_alphanumeric();
        !is_usual || matches!(c, '"' | '<' | '>' | '`' | '\\' | '{' | '}' | '|' | '^')
    };
    let end = text.find(is_over).unwrap_or(text.len());
    text[..end].trim_end_matches(NOT_LAST)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<&str> {
        let all = addresses(text).into_iter();
        all.map(|(range, _)| &text[range]).collect()
    }

    #[test]
    fn an_address_ends_where_the_text_around_it_goes_on() {
        for (text, wanted) in [
            ("https://example.com/33", "https://example.com/33"),
            ("See http://localhost:8080.", "http://localhost:8080"),
            ("(https://a.example/b),", "https://a.example/b"),
            ("[here](https://a.example/b)", "https://a.example/b"),
            ("https://a.example/b_(c) too", "https://a.example/b_(c)"),
            ("'https://a.example/?b=c&d',", "https://a.example/?b=c&d"),
            ("{\"url\":\"https://a.example\"}", "https://a.example"),
            ("**https://a.example/b**", "https://a.example/b"),
            ("│https://a.example/b│", "https://a.example/b"),
            ("git+https://a.example/b.git", "https://a.example/b.git"),
            ("http://[::1]:3000/", "http://[::1]:3000/"),
            (
                "https://a.example/https://b.example",
                "https://a.example/https://b.example",
            ),
        ] {
            assert_eq!(found(text), [wanted], "{text}");
        }
    }

    #[test]
    fn a_line_can_have_several() {
        let text = "[a](https://a.example)[b](http://b.example) https://c.example";
        let all = ["https://a.example", "http://b.example", "https://c.example"];
        assert_eq!(found(text), all);
    }

    #[test]
    fn what_is_no_address_of_the_web_is_none() {
        for text in [
            "",
            "example.com",
            "https://",
            "http:// a",
            "ftp://a.example",
            "file:///etc/passwd",
            "xhttps://a.example",
        ] {
            assert_eq!(found(text), Vec::<&str>::new(), "{text}");
        }
    }
}
