//! Titles without the key of their story, and without the signs that stood around it.

use crate::domain::is_github_repo;

const KEY: &str = "{key}";
const TITLE: &str = "{title}";
/// Stands for the key inside of a sentence.
const THE_STORY: &str = "the story";
const ANOTHER_STORY: &str = "another story";
const OPENING: [char; 4] = ['(', '[', '<', '{'];
const CLOSING: [char; 4] = [')', ']', '>', '}'];
const QUOTES: [char; 3] = ['"', '\'', '`'];

/// The setting for titles without the key. `None` if nobody can tell what is left of it, such
/// as of `{title} (see {key})`.
pub(super) fn pattern_without_key(pattern: &str) -> Option<String> {
    let mut rest = pattern.to_string();
    while let Some(place) = Place::find(&rest, Keys::One(KEY)) {
        let has_open_end = place.start.ends_with(['(', '[', '<'])
            || place.end.starts_with([')', ']', '>'])
            || place.start.ends_with(QUOTES)
            || place.end.starts_with(QUOTES);
        if has_open_end {
            return None;
        }
        let between = if place.start.is_empty() || place.end.is_empty() {
            ""
        } else {
            one_of(place.left, place.right)?
        };
        rest = format!("{}{between}{}", place.start, place.end);
    }
    Some(if rest.contains(TITLE) {
        rest
    } else {
        format!("{rest} {TITLE}")
    })
}

/// Which of two separators stays if nothing is between them any more.
fn one_of<'a>(left: &'a str, right: &'a str) -> Option<&'a str> {
    let is_type_end = |sign: &str| sign.trim() == ":";
    match (left.trim(), right.trim()) {
        ("", "") => Some(if left.is_empty() { right } else { left }),
        ("", _) => Some(right),
        (_, "") => Some(left),
        (one, other) if one == other => Some(left),
        _ if is_type_end(right) => Some(right),
        _ if is_type_end(left) => Some(left),
        _ => None,
    }
}

/// A title that somebody wrote, without the key. Inside of a sentence, other words stand for
/// it.
pub(super) fn title_without_key(title: &str, key: &str) -> String {
    title_without(title, Keys::One(key))
}

/// The same without the other keys of the project.
pub fn title_without_keys(title: &str, key: &str) -> String {
    title_without(title, Keys::Project(key))
}

fn title_without(title: &str, keys: Keys<'_>) -> String {
    let mut text = title.to_string();
    while let Some(place) = Place::find(&text, keys) {
        let Place {
            start,
            left,
            right,
            end,
            is_in_brackets,
            instead,
        } = place;
        let is_first = start.is_empty() || matches!(left.trim(), ":" | "!:");
        let is_alone = !right.is_empty() || end.is_empty();
        text = if start.is_empty() && (is_in_brackets || is_alone) {
            end.into()
        } else if is_in_brackets {
            format!("{start}{}{right}{end}", left.trim_end())
        } else if is_first && is_alone {
            format!("{start}{left}{end}")
        } else if end.is_empty() && !left.trim().is_empty() {
            start.into()
        } else {
            format!("{start}{left}{instead}{right}{end}")
        };
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The same for a text with several lines, which stay as they are.
pub fn text_without_keys(text: &str, key: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(found) = find(rest, Keys::Project(key)) {
        safe += &rest[..found.at];
        safe += found.in_a_sentence();
        rest = &rest[found.end()..];
    }
    safe + rest
}

/// How often this key or another one of its project is there.
pub(super) fn count_keys(text: &str, key: &str) -> usize {
    let mut rest = text;
    let mut count = 0;
    while let Some(found) = find(rest, Keys::Project(key)) {
        count += 1;
        rest = &rest[found.end()..];
    }
    count
}

/// Where a key is, and what is around it.
struct Place<'a> {
    start: &'a str,
    /// What separates the key from the words before and after it.
    left: &'a str,
    right: &'a str,
    end: &'a str,
    /// They have nothing else in them, and go with the key.
    is_in_brackets: bool,
    /// What a sentence has there without the key.
    instead: &'static str,
}

impl<'a> Place<'a> {
    fn find(text: &'a str, keys: Keys<'_>) -> Option<Self> {
        let found = find(text, keys)?;
        let (mut before, mut after) = (&text[..found.at], &text[found.end()..]);
        let mut pairs = OPENING.into_iter().zip(CLOSING);
        let inside = pairs.find_map(|(opening, closing)| {
            Some((before.strip_suffix(opening)?, after.strip_prefix(closing)?))
        });
        if let Some(outside) = inside {
            (before, after) = outside;
        }
        let separates = |c: char| {
            let is_around = [&OPENING[..], &CLOSING, &QUOTES].concat().contains(&c);
            !c.is_alphanumeric() && !is_around
        };
        let start = before.trim_end_matches(separates);
        let end = after.trim_start_matches(separates);
        Some(Self {
            start,
            left: &before[start.len()..],
            right: &after[..after.len() - end.len()],
            end,
            is_in_brackets: inside.is_some(),
            instead: found.in_a_sentence(),
        })
    }
}

/// Which keys are looked for.
#[derive(Clone, Copy)]
enum Keys<'a> {
    One(&'a str),
    /// This one and all others of its project, since an agent also reads about the stories
    /// beside its own.
    Project(&'a str),
}

#[derive(Clone, Copy)]
struct Found {
    at: usize,
    long: usize,
    /// Whether it is the key itself, not another one of the project.
    is_own: bool,
}

impl Found {
    fn end(self) -> usize {
        self.at + self.long
    }

    fn in_a_sentence(self) -> &'static str {
        if self.is_own {
            THE_STORY
        } else {
            ANOTHER_STORY
        }
    }
}

/// Whether the key of this story or of another one in its project can be read there.
pub fn names_key(text: &str, key: &str) -> bool {
    find(text, Keys::Project(key)).is_some()
}

/// Not a part of a longer key, such as `PAY-1` in `PAY-12`.
fn find(text: &str, keys: Keys<'_>) -> Option<Found> {
    let (Keys::One(key) | Keys::Project(key)) = keys;
    let project = match keys {
        Keys::One(_) => None,
        Keys::Project(key) => project(key),
    };
    if key.is_empty() {
        return None;
    }
    let is_part = |c: char| c.is_ascii_alphanumeric();
    let mut before = None;
    text.char_indices().find_map(|(at, sign)| {
        let last = before.replace(sign);
        if last.is_some_and(is_part) && key.starts_with(is_part) {
            return None;
        }
        let rest = &text[at..];
        let ends = |long: &usize| !key.ends_with(is_part) || !rest[*long..].starts_with(is_part);
        let own = start_like(rest, key).filter(ends);
        let other = || {
            let start = start_like(rest, project?)?;
            let digits = rest[start..].bytes().take_while(u8::is_ascii_digit).count();
            Some(start + digits).filter(|long| digits > 0 && ends(long))
        };
        let is_own = own.is_some();
        let long = own.or_else(other)?;
        Some(Found { at, long, is_own })
    })
}

/// `PAY-` of `PAY-1`, and `shop/web#` of an issue on GitHub.
fn project(key: &str) -> Option<&str> {
    if let Some((repo, number)) = key.split_once('#') {
        let is_number = !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit());
        return (is_number && is_github_repo(repo)).then(|| &key[..=repo.len()]);
    }
    let (name, number) = key.split_at(key.rfind('-')? + 1);
    let is_number = !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit());
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    (is_number && name.len() > 1 && name.chars().all(is_name)).then_some(name)
}

/// How long the start of the text is that a reader takes for these words.
fn start_like(text: &str, words: &str) -> Option<usize> {
    let mut signs = text.chars();
    words.chars().try_fold(0, |long, wanted| {
        let sign = signs.next()?;
        let is_same = sign.eq_ignore_ascii_case(&wanted) || wanted == '-' && is_hyphen(sign);
        is_same.then(|| long + sign.len_utf8())
    })
}

/// Some models write such ones by themselves.
fn is_hyphen(sign: char) -> bool {
    matches!(
        sign,
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{fe58}' | '\u{fe63}' | '\u{ff0d}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_issues_of_the_repo_go_from_a_text() {
        let text = "For Shop/Web#12, after shop/web#7. Like shop/web-app#12 and #12.";
        assert_eq!(
            text_without_keys(text, "shop/web#12"),
            "For the story, after another story. Like shop/web-app#12 and #12."
        );
    }
}
