//! What a story leaves open. A template can begin sentences, such as `As a` and `so that`, and
//! an AI then likes to write behind them that this is still open. Nobody can read that, so it
//! comes out again, but only word for word as the AI has named it.

use std::collections::HashSet;

use serde::Deserialize;

const ENDS: [char; 3] = ['.', '!', '?'];
const BETWEEN: [char; 2] = [',', ';'];

/// Words after which a sentence goes on, in English and German.
const GOES_ON: [&str; 9] = ["a", "an", "to", "that", "als", "damit", "dass", "ich", "um"];
/// With a capital letter, they only begin a sentence, or a name such as `The Hague`.
const BEGINS: [&str; 5] = ["The", "It", "This", "There", "Nobody"];
/// The same in German, where the next word doesn't tell a name.
const BEGINS_GERMAN: [&str; 6] = ["Der", "Die", "Das", "Es", "Dies", "Niemand"];

/// Something that the template asks for and the note doesn't say.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Gap {
    /// What stands in the text only because of it.
    pub words: String,
    pub question: String,
}

/// The text without these words, or `None` if it isn't clear what belongs to them, or if
/// something of the note would go too.
pub(super) fn without(text: &str, words: &str, note: &str) -> Option<String> {
    let words = words.trim();
    if words.is_empty() {
        return Some(text.into());
    }
    let mut places = text.match_indices(words);
    let (start, _) = places.next()?;
    let is_one_part = !words.contains("\n\n") && !words.lines().any(is_heading);
    if places.next().is_some() || !is_one_part || holds_more(words) {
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
    let had_end = after.starts_with(ENDS) || words.ends_with(ENDS) && !words.ends_with("??");
    let after = after.trim_start_matches(|sign| stops(sign) || sign == ' ');
    // What stands before it loses the rest of its sentence, unless that goes on below.
    let next = after.trim_start_matches(' ');
    let next = next.strip_prefix('\n').unwrap_or(next);
    let is_last = !next.lines().next().is_some_and(goes_on)
        || had_end && bare(next).starts_with(char::is_uppercase);
    let left = if is_first {
        let above = &before[..before.len() - line.len()];
        let begins = is_item(line) || !above.lines().next_back().is_some_and(is_prose);
        let (marks, after) = match after.strip_prefix('\n') {
            Some(below) => ("", below),
            None if after.is_empty() => ("", after),
            None => (line, after),
        };
        match () {
            () if begins => format!("{above}{marks}{}", with_capital(after)),
            () if is_last => format!("{}{marks}{after}", with_end(above, "\n")),
            () => format!("{above}{marks}{after}"),
        }
    } else {
        let between = if is_end { "" } else { " " };
        if is_last {
            format!("{}{after}", with_end(before, between))
        } else {
            format!("{}{between}{after}", before.trim_end())
        }
    };
    if loses_words(note, words, &left) {
        return None;
    }
    // Below a heading with nothing else, a whole sentence about it can stay.
    let is_kept = !keeps_all_parts(text, &left);
    Some(if is_kept { text.into() } else { left })
}

/// Whether something that the user has written is gone. An AI can name a whole sentence
/// although only a part of it is open.
fn loses_words(note: &str, gone: &str, left: &str) -> bool {
    /// Words with other endings count as the same.
    const START: usize = 5;
    let starts = |text: &str, least: usize| -> HashSet<String> {
        let words = text.split(|sign: char| !sign.is_alphanumeric());
        let words = words.filter(|word| word.chars().count() >= least || is_special(word));
        let words = words.map(str::to_lowercase);
        let words = words.filter(|word| !GOES_ON.contains(&word.as_str()));
        words
            .map(|word| word.chars().take(START).collect())
            .collect()
    };
    // The short words only count if the note has no others: each sentence has some of them.
    let has_long = note.split(|sign: char| !sign.is_alphanumeric());
    let has_long = has_long
        .into_iter()
        .any(|word| word.chars().count() >= START);
    let least = if has_long { START } else { 3 };
    let (gone, left) = (starts(gone, 1), starts(left, 1));
    let mut words = starts(note, least).into_iter();
    words.any(|word| gone.contains(&word) && !left.contains(&word))
}

/// Such as `30` or `SSO`, which say a lot however short they are.
fn is_special(word: &str) -> bool {
    let capitals = word.chars().filter(|sign| sign.is_uppercase());
    word.contains(char::is_numeric) || capitals.count() > 1
}

/// Whether the next sentence of a template begins in these words too, such as after `As a user`.
fn holds_more(words: &str) -> bool {
    let words = words.to_lowercase();
    ["want to", "möchte", "so that"].iter().any(|next| {
        let before = words.find(next).map(|at| words[..at].split_whitespace());
        before.is_some_and(|before| before.count() > 1)
    })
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
        let is_same_part = between > 0 && !after[..between].contains("\n\n");
        if is_same_part && is_word && !is_name(word, note) {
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
    let small: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let small: Vec<&str> = small.iter().map(String::as_str).collect();
    // Other words can stand at the end of a line without a full stop.
    let stops = match small[..] {
        [.., "so", "that"] | [.., "as", "a" | "an"] | [.., "als"] | ["damit"] => true,
        [.., before, "damit"] => before.ends_with(','),
        _ => false,
    };
    let mut at = 1..words.len();
    stops
        || at.any(|at| {
            let (one, next) = (small[at - 1], words[at]);
            let is_small = |word: &&str| word.starts_with(char::is_lowercase);
            let begins = BEGINS_GERMAN.contains(&next)
                || BEGINS.contains(&next) && words.get(at + 1).is_some_and(is_small);
            // Such as `change the title to …`.
            let is_wish = one != "to" || at > 1 && small[at - 2] == "want";
            // `A` alone is a name, such as in `plan A`.
            words[at - 1] != "A" && GOES_ON.contains(&one) && (begins || is_open(next) && is_wish)
        })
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

/// Whether a sentence can go on in this line.
fn goes_on(line: &str) -> bool {
    is_prose(line) && !is_item(line)
}

/// Without the marks of lists and bold words.
fn bare(line: &str) -> &str {
    line.trim_start_matches(|sign: char| !sign.is_alphanumeric())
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
