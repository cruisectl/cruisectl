//! Sentences that a template only begins, such as `As a`, `I want to` and `so that`, each on a
//! line of its own. What an AI writes behind them can be a sentence too, and then nobody can
//! read the two together.

use std::ops::Range;

use super::hints::plain;
use super::sections::without_mark;
use super::template::Template;

/// Words with which only a new sentence begins, if they have a capital letter.
const FIRST_WORDS: [&str; 15] = [
    "The", "A", "An", "It", "This", "That", "There", "No", "Not", "Nobody", "Who", "Which", "What",
    "Unclear", "Unknown",
];
const ENDS: [char; 3] = ['.', '!', '?'];

/// How the sentences of a template begin, in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Beginnings(Vec<String>);

/// A beginning in a text, with all up to the next one.
struct Piece {
    /// Its number in the template.
    number: usize,
    /// With the marks before it, such as those of bold words.
    start: usize,
    rest: Range<usize>,
}

impl Template {
    pub(crate) fn beginnings(&self) -> Beginnings {
        let text = plain(&self.text).text;
        let mut all = Vec::new();
        for place in paragraphs(&text) {
            let lines: Vec<&str> = text[place].lines().map(bare).collect();
            // A single line can be a note of the team, and one that ends is a sentence.
            let is_open = |line: &&str| line.ends_with(char::is_alphanumeric);
            if lines.len() > 1 && lines.iter().all(is_open) {
                all.extend(lines.into_iter().map(String::from));
            }
        }
        Beginnings(all)
    }
}

impl Beginnings {
    /// The text without the beginnings that the AI couldn't finish and what it wrote behind
    /// them. Also those that are gone.
    pub fn without(&self, text: &str, unsaid: &[String]) -> (String, Vec<&str>) {
        let unsaid: Vec<String> = unsaid.iter().map(|one| folded(one)).collect();
        let is_unsaid = |piece: &Piece| unsaid.contains(&folded(&self.0[piece.number]));
        let (mut out, mut gone, mut done) = (String::new(), Vec::new(), 0);
        for place in paragraphs(text) {
            let pieces = self.pieces(text, &place);
            let Some(first) = pieces.first() else {
                continue;
            };
            out.push_str(&text[done..first.start]);
            done = place.end;
            let mut sentence = String::new();
            for piece in &pieces {
                if is_unsaid(piece) {
                    gone.push(self.0[piece.number].as_str());
                } else {
                    sentence.push_str(&text[piece.start..piece.rest.start]);
                    sentence.push_str(&self.going_on(piece, &text[piece.rest.clone()]));
                }
            }
            if is_unsaid(first) {
                sentence = with_capital(&sentence);
            }
            if pieces.last().is_some_and(is_unsaid) {
                sentence = with_end(&sentence);
            }
            out.push_str(&sentence);
        }
        out.push_str(&text[done..]);
        (out, gone)
    }

    /// The first beginning that nobody can read together with what stands behind it.
    pub fn broken(&self, text: &str) -> Option<&str> {
        let paragraphs = paragraphs(text).into_iter();
        let mut all = paragraphs.flat_map(|place| {
            let pieces = self.pieces(text, &place);
            let last = pieces.len().saturating_sub(1);
            let pieces = pieces.into_iter().enumerate();
            pieces.map(move |(at, piece)| (piece, at < last))
        });
        let broken = all.find(|(piece, goes_on)| {
            let rest = bare(&text[piece.rest.clone()]);
            let word = first_word(rest);
            let is_new = rest.starts_with(char::is_uppercase);
            !rest.contains(char::is_alphanumeric)
                || FIRST_WORDS.contains(&word)
                || is_new && *goes_on && rest.ends_with(ENDS)
        });
        broken.map(|(piece, _)| self.0[piece.number].as_str())
    }

    /// The beginnings in a paragraph. They only count in the order of the template: `as a` can
    /// also stand in the middle of a wish.
    fn pieces(&self, text: &str, place: &Range<usize>) -> Vec<Piece> {
        let part = &text[place.clone()];
        let mut pieces: Vec<Piece> = Vec::new();
        let (mut next, mut before) = (0, '\n');
        for (at, sign) in part.char_indices() {
            let is_word = before == '\n' || before.is_whitespace() && !pieces.is_empty();
            before = sign;
            if !is_word
                || pieces
                    .last()
                    .is_some_and(|last| place.start + at < last.rest.start)
            {
                continue;
            }
            let marks = part[at..].len() - part[at..].trim_start_matches(is_mark).len();
            let words = &part[at + marks..];
            let mut left = self.0.iter().enumerate().skip(next);
            let found = left.find_map(|(number, one)| Some((number, length_of(one, words)?)));
            let Some((number, length)) = found else {
                continue;
            };
            let start = place.start + at;
            if let Some(last) = pieces.last_mut() {
                last.rest.end = start;
            }
            pieces.push(Piece {
                number,
                start,
                rest: start + marks + length..place.end,
            });
            next = number + 1;
        }
        pieces
    }

    /// Behind an English `to`, the first word is no name, so a capital letter is a slip.
    fn going_on(&self, piece: &Piece, rest: &str) -> String {
        let word = first_word(bare(rest));
        let mut signs = word.chars();
        let is_slip = signs.next().is_some_and(char::is_uppercase)
            && !signs.as_str().is_empty()
            && signs.as_str().chars().all(char::is_lowercase);
        if is_slip && self.0[piece.number].ends_with(" to") {
            return rest.replacen(word, &word.to_lowercase(), 1);
        }
        rest.into()
    }
}

/// Lines of plain words that belong together. No headings, lists, quotes, tables or code.
fn paragraphs(text: &str) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = Vec::new();
    let (mut at, mut is_code, mut goes_on) = (0, false, false);
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        let words = line.trim();
        let is_fence = words.starts_with("```") || words.starts_with("~~~");
        is_code ^= is_fence;
        let is_other = is_code
            || is_fence
            || words.is_empty()
            || words.starts_with(['#', '|'])
            || without_mark(words).is_some();
        if is_other {
            goes_on = false;
            continue;
        }
        let end = start + line.trim_end().len();
        match all.last_mut().filter(|_| goes_on) {
            Some(last) => last.end = end,
            None => all.push(start..end),
        }
        goes_on = true;
    }
    all
}

fn is_mark(sign: char) -> bool {
    sign == '*' || sign == '_' || sign == ' '
}

/// Without spaces and the marks of bold words.
fn bare(text: &str) -> &str {
    text.trim_matches(|sign: char| is_mark(sign) || sign.is_whitespace())
}

/// As an AI copies it.
fn folded(beginning: &str) -> String {
    let words = beginning.trim_matches(|sign: char| !sign.is_alphanumeric());
    words.to_lowercase()
}

fn first_word(text: &str) -> &str {
    let end = text.find(|sign: char| !sign.is_alphanumeric());
    &text[..end.unwrap_or(text.len())]
}

/// How much of the text this beginning is, whatever letters are capital.
fn length_of(beginning: &str, text: &str) -> Option<usize> {
    let mut signs = text.char_indices();
    for wanted in beginning.chars() {
        let (_, sign) = signs.next()?;
        if !sign.to_lowercase().eq(wanted.to_lowercase()) {
            return None;
        }
    }
    let rest = signs.as_str();
    (!rest.starts_with(char::is_alphanumeric)).then(|| text.len() - rest.len())
}

fn with_capital(sentence: &str) -> String {
    let Some(at) = sentence.find(char::is_alphanumeric) else {
        return sentence.into();
    };
    let (marks, words) = sentence.split_at(at);
    let mut signs = words.chars();
    let first = signs.next().into_iter().flat_map(char::to_uppercase);
    marks.chars().chain(first).chain(signs).collect()
}

/// It went on, and now it doesn't.
fn with_end(sentence: &str) -> String {
    let words = sentence.trim_end().trim_end_matches([',', ';']);
    if words.is_empty() || words.ends_with(ENDS) {
        return words.into();
    }
    format!("{words}.")
}

#[cfg(test)]
#[path = "sentences_tests.rs"]
mod tests;
