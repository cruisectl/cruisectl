//! Codes that a terminal obeys, as one character or as a row of them.

/// The text without the codes that color it, move the cursor or set a title.
/// A code without an end hides nothing: what follows it stays.
pub(crate) fn without_codes(text: &str) -> String {
    let is_start = |c: char| {
        matches!(
            c,
            '\u{1b}' | '\u{90}' | '\u{98}' | '\u{9b}' | '\u{9d}'..='\u{9f}'
        )
    };
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    // Once an end is missing it stays missing. Looking for it each time would
    // take forever on a line full of such codes.
    let mut has_end = true;
    while let Some(at) = rest.find(is_start) {
        result.push_str(&rest[..at]);
        rest = after_code(&rest[at..], &mut has_end);
    }
    result + rest
}

/// What follows the code at the start of the text.
fn after_code<'a>(code: &'a str, has_end: &mut bool) -> &'a str {
    let mut chars = code.chars();
    let start = match chars.next() {
        Some('\u{1b}') => chars.clone().next().unwrap_or('\u{1b}'),
        // The same codes as one character.
        Some('\u{9b}') => return after_params(chars.as_str()),
        _ => return after_string(chars.as_str(), has_end),
    };
    let after_escape = chars.as_str();
    match start {
        '[' => after_params(&after_escape[1..]),
        ']' | 'P' | 'X' | '^' | '_' => after_string(&after_escape[1..], has_end),
        ' '..='/' => after_final(after_escape.trim_start_matches(|c| matches!(c, ' '..='/'))),
        _ => after_final(after_escape),
    }
}

/// After codes such as `[31m`.
fn after_params(text: &str) -> &str {
    after_final(text.trim_start_matches(|c| matches!(c, ' '..='?')))
}

fn after_final(text: &str) -> &str {
    text.strip_prefix(|c| matches!(c, '0'..='~'))
        .unwrap_or(text)
}

/// After codes that hold a text of their own, such as the title of the window.
fn after_string<'a>(text: &'a str, has_end: &mut bool) -> &'a str {
    if !*has_end {
        return text;
    }
    let mut chars = text.char_indices().peekable();
    let mut end = None;
    // One look at each character: a search per kind of end would go through the
    // whole rest again and again for a kind that is missing.
    while let Some((at, c)) = chars.next() {
        let is_escape = c == '\u{1b}' && chars.peek().is_some_and(|(_, next)| *next == '\\');
        if is_escape || matches!(c, '\u{7}' | '\u{9c}') {
            end = Some(at + c.len_utf8() + usize::from(is_escape));
            break;
        }
    }
    *has_end = end.is_some();
    &text[end.unwrap_or(0)..]
}
