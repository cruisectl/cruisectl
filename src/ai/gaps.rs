//! What a story leaves open. A template can begin sentences, such as `As a` and `so that`, and
//! an AI then likes to write behind them that this is still open. Nobody can read that, so it
//! comes out again, but only word for word as the AI has named it.

use serde::Deserialize;

const ENDS: [char; 3] = ['.', '!', '?'];
const BETWEEN: [char; 2] = [',', ';'];

/// Words after which a sentence goes on, in English and German.
const GOES_ON: [&str; 9] = ["a", "an", "to", "that", "als", "damit", "dass", "ich", "um"];
/// Those with which no text ends.
const NEEDS_MORE: [&str; 5] = ["a", "an", "that", "als", "damit"];
/// With a capital letter, they only begin a sentence.
const BEGINS: [&str; 10] = [
    "It", "This", "There", "Nobody", "Der", "Die", "Das", "Es", "Dies", "Niemand",
];

/// Something that the template asks for and the note doesn't say.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Gap {
    /// What stands in the text only because of it.
    pub words: String,
    pub question: String,
}

/// The text without these words, or `None` if it isn't clear what belongs to them.
pub(super) fn without(text: &str, words: &str) -> Option<String> {
    let words = words.trim();
    if !has_words(words) && !is_open(words) {
        return Some(text.into());
    }
    let mut places = text.match_indices(words);
    let Some((start, _)) = places.next() else {
        // The AI can have left them out. If they are only written in another way, they stay.
        let mut lines = text.lines().map(bare);
        let begins = first_two(bare(words));
        return (!lines.any(|line| first_two(line) == begins)).then(|| text.into());
    };
    let is_one_part = !words.contains("\n\n") && !words.lines().any(is_heading);
    if places.next().is_some() || !is_one_part {
        return None;
    }
    let (before, after) = (&text[..start], &text[start + words.len()..]);
    let line = &before[before.rfind('\n').map_or(0, |at| at + 1)..];
    let is_first = !line.contains(char::is_alphabetic);
    let after = after.trim_start_matches(' ');
    let stops = |sign| ENDS.contains(&sign) || BETWEEN.contains(&sign);
    let is_end = after.is_empty() || after.starts_with('\n');
    let is_whole = is_end || words.ends_with(stops) || after.starts_with(stops);
    if !(is_whole && (is_first || line.ends_with(' '))) {
        return None;
    }
    let after = after.trim_start_matches(|sign| stops(sign) || sign == ' ');
    let left = if is_first {
        let above = &before[..before.len() - line.len()];
        let begins = is_item(line) || above.lines().next_back().is_none_or(|line| !is_prose(line));
        let (marks, after) = match after.strip_prefix('\n') {
            Some(below) => ("", below),
            None if after.is_empty() => ("", after),
            None => (line, after),
        };
        let after = if begins {
            with_capital(after)
        } else {
            after.into()
        };
        let ends = after.lines().next().is_none_or(|line| !is_prose(line));
        let above = if ends && !begins {
            with_end(above, "\n")
        } else {
            above.into()
        };
        format!("{above}{marks}{after}")
    } else if after.is_empty() || after.starts_with('\n') {
        let goes_on = after
            .strip_prefix('\n')
            .and_then(|below| below.lines().next());
        if goes_on.is_some_and(is_prose) {
            format!("{}{after}", before.trim_end())
        } else {
            format!("{}{after}", with_end(before, ""))
        }
    } else {
        format!("{before}{after}")
    };
    // Below a heading with nothing else, a whole sentence about it can stay.
    let is_kept = !keeps_all_parts(text, &left);
    Some(if is_kept { text.into() } else { left })
}

/// Some begin a new sentence behind `I want to`. The words of the user show what is a name.
pub(super) fn going_on(text: &str, note: &str) -> String {
    const BEFORE: &str = "want to";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(BEFORE) {
        let (before, after) = rest.split_at(at + BEFORE.len());
        out.push_str(before);
        rest = after;
        let between = after.len() - after.trim_start_matches(['*', '_', ' ', '\n']).len();
        let word = after[between..].split(|sign: char| !sign.is_alphanumeric());
        let word = word.into_iter().next().unwrap_or_default();
        let mut signs = word.chars();
        let is_capital = signs.next().is_some_and(char::is_uppercase);
        let small = signs.as_str();
        let is_word = is_capital && !small.is_empty() && small.chars().all(char::is_lowercase);
        if between > 0 && is_word && !is_name(word, note) {
            out.push_str(&after[..between]);
            out.push_str(&word.to_lowercase());
            rest = &after[between + word.len()..];
        }
    }
    out + rest
}

/// Whether a sentence stops in the middle, or another one begins there.
pub(super) fn is_broken(text: &str) -> bool {
    let mut paragraph: Vec<&str> = Vec::new();
    let mut is_code = false;
    for line in text.lines().chain([""]) {
        let is_fence = line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~");
        is_code ^= is_fence;
        let is_prose = is_prose(line) && !is_code && !is_fence;
        if (!is_prose || is_item(line)) && is_broken_paragraph(&paragraph) {
            return true;
        }
        if !is_prose || is_item(line) {
            paragraph.clear();
        }
        if is_prose {
            let words = line
                .split_whitespace()
                .map(|word| word.trim_matches(['*', '_']));
            paragraph.extend(words.filter(|word| !word.is_empty()));
        }
    }
    false
}

/// Whether the word has its capital letter also in the middle of a sentence.
fn is_name(word: &str, note: &str) -> bool {
    let mut places = note.match_indices(word);
    places.any(|(at, _)| {
        let before = note[..at].trim_end_matches(' ');
        before.ends_with(|sign: char| !ENDS.contains(&sign) && !":\n-*".contains(sign))
    })
}

fn is_broken_paragraph(words: &[&str]) -> bool {
    // `A` alone is a name, such as in `plan A`.
    let is_one_of =
        |list: &[&str], word: &str| word != "A" && list.contains(&word.to_lowercase().as_str());
    let last = words
        .last()
        .is_some_and(|word| is_one_of(&NEEDS_MORE, word));
    let pairs = words.iter().zip(&words[words.len().min(1)..]).enumerate();
    let mut breaks = pairs.filter(|(at, (one, next))| {
        let small = |word: &&&str| word.starts_with(char::is_lowercase);
        // Such as `The user`, but not a name such as `The Hague`.
        let is_the = **next == "The" && words.get(at + 2).as_ref().is_some_and(small);
        is_one_of(&GOES_ON, one) && (BEGINS.contains(next) || is_the || is_open(next))
    });
    last || breaks.next().is_some()
}

/// Such as `???` or `…`.
fn is_open(word: &str) -> bool {
    let signs = word.trim_end_matches([',', '.']);
    let signs = if signs.is_empty() { word } else { signs };
    !signs.is_empty() && signs.chars().all(|sign| "?…._".contains(sign))
}

fn keeps_all_parts(before: &str, after: &str) -> bool {
    let empty = |text: &str| {
        let mut parts = vec![false];
        for line in text.lines() {
            if is_heading(line) {
                parts.push(false);
            } else if let Some(part) = parts.last_mut() {
                *part |= has_words(line);
            }
        }
        parts.into_iter().filter(|has_words| !has_words).count()
    };
    empty(before) == empty(after)
}

fn has_words(text: &str) -> bool {
    text.contains(char::is_alphanumeric)
}

fn is_heading(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

fn is_item(line: &str) -> bool {
    let line = line.trim_start();
    let after_number = line.trim_start_matches(|sign: char| sign.is_ascii_digit());
    let is_numbered = after_number.len() < line.len() && after_number.starts_with(['.', ')']);
    is_numbered
        || ["- ", "* ", "+ ", ">", "|"]
            .iter()
            .any(|mark| line.starts_with(mark))
}

fn is_prose(line: &str) -> bool {
    !line.trim().is_empty() && !is_heading(line)
}

/// Without the marks of lists and bold words.
fn bare(line: &str) -> &str {
    line.trim_start_matches(|sign: char| !sign.is_alphanumeric())
}

fn first_two(line: &str) -> Vec<String> {
    let words = line.split_whitespace().take(2);
    words.map(str::to_lowercase).collect()
}

fn with_capital(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    let Some(at) = line.find(char::is_alphanumeric).filter(|_| is_prose(line)) else {
        return text.into();
    };
    let (marks, words) = text.split_at(at);
    let mut signs = words.chars();
    let first = signs.next().into_iter().flat_map(char::to_uppercase);
    marks.chars().chain(first).chain(signs).collect()
}

/// It went on, and now it doesn't.
fn with_end(text: &str, end: &str) -> String {
    let words = text.trim_end().trim_end_matches(BETWEEN);
    let stop = if words.ends_with(char::is_alphanumeric) {
        "."
    } else {
        ""
    };
    format!("{words}{stop}{end}")
}

#[cfg(test)]
#[path = "gaps_tests.rs"]
mod tests;
