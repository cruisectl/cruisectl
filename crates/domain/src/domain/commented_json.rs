//! JSON as people write it in settings: with comments, and a comma after the last entry.

/// The same text without them, so that a usual reader takes it.
pub fn plain_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    // Where a comma stands that nothing but space has followed yet.
    let mut comma = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let length = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if let Some(comment) = rest.strip_prefix("/*") {
            comment.find("*/").map_or(rest.len(), |end| end + 4)
        } else {
            let length = if c == '"' { string(rest) } else { c.len_utf8() };
            if matches!(c, ']' | '}')
                && let Some(at) = comma
            {
                out.remove(at);
            }
            if !c.is_whitespace() {
                comma = (c == ',').then_some(out.len());
            }
            out.push_str(&rest[..length]);
            length
        };
        rest = &rest[length..];
    }
    out
}

/// How long the string at the start of the text is, with its quotes.
fn string(text: &str) -> usize {
    let mut is_escaped = false;
    for (at, c) in text.char_indices().skip(1) {
        match c {
            _ if is_escaped => is_escaped = false,
            '\\' => is_escaped = true,
            '"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::plain_json;

    #[test]
    fn comments_and_last_commas_are_gone_but_texts_stay() {
        let text = r#"{
            // "a": 1,
            "b": "// no, /* no */ \\\" ,]", /* , */
            "c": [1, 2, /* 3 */ ], // the last one
        }"#;
        let read: Value = serde_json::from_str(&plain_json(text)).expect("JSON");
        assert_eq!(read, json!({"b": "// no, /* no */ \\\" ,]", "c": [1, 2]}));
        // Whoever writes at the moment leaves such texts for a while.
        for broken in ["", "/", "/*", "/*/", "//", "\"", "\"\\", ",", ",}", "{\"é"] {
            plain_json(broken);
        }
    }
}
