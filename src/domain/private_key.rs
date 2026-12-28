//! Finds private keys as most programs write them: lines of Base64 between one that says
//! `BEGIN` and one that says `END`.
//!
//! Whoever looks for one uses this, so that all find the same ones. It expects a text that
//! went through [`crate::clean::clean_but_tabs`].

use std::ops::Range;

const DASHES: &str = "-----";
/// Programs break the lines after 60 characters at the earliest.
const LONG: usize = 60;
/// Of the last lines, so many can be shorter: the rest of the key, and its checksum.
const SHORT: usize = 2;
/// What programs write between the first line and the key itself.
const HEADERS: [&str; 7] = [
    "Proc-Type:",
    "DEK-Info:",
    "Version:",
    "Comment:",
    "Hash:",
    "Charset:",
    "MessageID:",
];

/// The first or the last line of a private key.
pub(crate) struct KeyEdge {
    pub is_begin: bool,
    /// Where it stands, without what is around it in its line.
    pub at: Range<usize>,
}

/// All of them, in their order. Any row of spaces counts as one. A key that has begun ends
/// whatever its last line calls it.
pub(crate) fn key_edges(text: &str) -> impl Iterator<Item = KeyEdge> {
    let mut from = 0;
    let mut is_inside = false;
    std::iter::from_fn(move || {
        while let Some(at) = text[from..].find(DASHES) {
            let at = from + at;
            // Longer rows of dashes end with these too.
            from = at + 1;
            let inner = at + DASHES.len();
            let rest = &text[inner..];
            let is = |word: &str| {
                let name = rest.strip_prefix(word);
                name.is_some_and(|name| name.starts_with(char::is_whitespace))
            };
            let is_begin = is("BEGIN");
            if !is_begin && !is("END") {
                continue;
            }
            let end = rest.find(DASHES)?;
            if is_name(&rest[..end]) || (is_inside && !is_begin) {
                is_inside = is_begin;
                from = inner + end + DASHES.len();
                return Some(KeyEdge {
                    is_begin,
                    at: at..from,
                });
            }
        }
        None
    })
}

/// Whether this ends as in `BEGIN RSA PRIVATE KEY`.
fn is_name(name: &str) -> bool {
    let mut words = name.split_whitespace().rev();
    let last = words.next();
    let key = if last == Some("BLOCK") {
        words.next()
    } else {
        last
    };
    key == Some("KEY") && words.next() == Some("PRIVATE") && words.next().is_some()
}

/// Where the lines of a key begin that this text ends with. What follows is its last line.
pub(crate) fn start_of_rest(text: &str) -> usize {
    // The last line can stand in quotes, with some of the key before it.
    let mut start = text.trim_end_matches(is_key_sign).len();
    let line = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let is_bare = is_around(&text[line..start]);
    let mut end = line;
    let mut others = 0;
    for line in text[..line].split_inclusive('\n').rev() {
        end -= line.len();
        let has_long = line.split(|c| !is_key_sign(c)).any(is_long);
        if has_long || (is_bare && is_key_line(line)) {
            start = end;
            // Above a long line, only such lines can follow.
            others = if has_long { SHORT } else { others };
        } else if !is_around(line) {
            others += 1;
            if others > SHORT {
                break;
            }
        }
    }
    start
}

/// Whether there is more than a key between its first and its last line. In a single line,
/// that is a key without line breaks, or the middle of a sentence about these two.
pub(crate) fn has_others(between: &str) -> bool {
    between.contains('\n') && !between.lines().all(can_be_of_key)
}

/// In doubt it is one. The number of the line can stand before it.
fn can_be_of_key(line: &str) -> bool {
    let start = line.trim_start_matches(|c: char| !c.is_alphabetic());
    let is_number = |word: &str| word.chars().all(|c| c.is_ascii_digit());
    let words = words(line).filter(|word| word.contains(char::is_alphanumeric));
    let is_header = HEADERS.iter().any(|name| start.starts_with(name));
    is_header || words.skip_while(|word| is_number(word)).count() <= 1
}

/// Whether nothing but a part of a key stands in this line, also a short last one.
fn is_key_line(line: &str) -> bool {
    let mut words = words(line);
    words.next().is_some_and(is_key_word) && words.next().is_none()
}

/// Whether this looks like a whole line from the middle of a key. In code, signs that put
/// it together with the next one can stand beside it.
pub(crate) fn is_long_line(line: &str) -> bool {
    let is_joint = |word: &str| !word.contains(char::is_alphanumeric);
    let mut words = words(line);
    words.any(is_long) && words.all(is_joint)
}

/// Whether a whole line of a key can be this word. Other long ones, such as checksums and
/// paths, rarely have capitals, small letters and digits.
fn is_long(word: &str) -> bool {
    word.len() >= LONG
        && is_key_word(word)
        && word.contains(|c: char| c.is_ascii_uppercase())
        && word.contains(|c: char| c.is_ascii_lowercase())
        && word.contains(|c: char| c.is_ascii_digit())
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(is_sign_around).filter(|word| !word.is_empty())
}

fn is_key_word(word: &str) -> bool {
    word.chars().all(is_key_sign)
}

fn is_around(line: &str) -> bool {
    line.chars().all(is_sign_around)
}

/// The signs of Base64, and the one before the `n` of a line break in quoted text.
fn is_key_sign(c: char) -> bool {
    c.is_ascii_alphanumeric() || "+/=\\".contains(c)
}

/// What stands around the lines where a text is quoted or is code.
fn is_sign_around(c: char) -> bool {
    c.is_whitespace() || ">|\"'`,".contains(c)
}
