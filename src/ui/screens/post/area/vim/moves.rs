//! Where Vim's moves lead in a text. All places are bytes at the start of a letter, or the end.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

/// Where a move leads, and what a deed with it takes.
pub(super) struct Move {
    pub to: usize,
    pub reach: Reach,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    /// Up to there, but not the letter there.
    Before,
    /// With the letter there.
    With,
    /// Up to there, but not over the end of the last line.
    Words,
    /// Up to there, which is the end of a line.
    ToEnd,
    /// Whole lines.
    Lines,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Blank,
    Word,
    Sign,
}

/// For `W`, `B` and `E`, all that isn't blank is a word.
fn kind(letter: &str, is_big: bool) -> Kind {
    match letter.chars().next() {
        None => Kind::Blank,
        Some(c) if c.is_whitespace() => Kind::Blank,
        Some(c) if is_big || c.is_alphanumeric() || c == '_' => Kind::Word,
        Some(_) => Kind::Sign,
    }
}

fn letter(text: &str, at: usize) -> Option<&str> {
    text[at..].graphemes(true).next()
}

fn letter_before(text: &str, at: usize) -> Option<(usize, &str)> {
    text[..at].grapheme_indices(true).next_back()
}

pub(super) fn next(text: &str, at: usize) -> usize {
    at + letter(text, at).map_or(0, str::len)
}

pub(super) fn previous(text: &str, at: usize) -> usize {
    letter_before(text, at).map_or(0, |(at, _)| at)
}

/// The line around this place, without its line break.
pub(super) fn line(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |at| at + 1);
    let end = text[at..].find('\n').map_or(text.len(), |end| at + end);
    start..end
}

/// The letter before in the same line.
pub(super) fn left(text: &str, at: usize) -> usize {
    previous(text, at).max(line(text, at).start)
}

/// The letter behind in the same line, or its end.
pub(super) fn right(text: &str, at: usize) -> usize {
    next(text, at).min(line(text, at).end)
}

/// Behind so many letters, if the line has them.
pub(super) fn letters_right(text: &str, at: usize, count: usize) -> Option<usize> {
    let mut letters = text[at..line(text, at).end].graphemes(true);
    let taken: Vec<&str> = letters.by_ref().take(count).collect();
    let length: usize = taken.iter().map(|letter| letter.len()).sum();
    (taken.len() == count).then_some(at + length)
}

/// The first letter of the line that starts here, or its end.
pub(super) fn first_letter(text: &str, start: usize) -> usize {
    let line = &text[start..line(text, start).end];
    start
        + line
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(line.len())
}

/// The start of a line so far below, or of the last one.
pub(super) fn lines_below(text: &str, at: usize, count: usize) -> usize {
    (0..count).fold(at, |at, _| match line(text, at).end {
        end if end < text.len() => end + 1,
        _ => at,
    })
}

/// The start of a line so far above, or of the first one.
pub(super) fn lines_above(text: &str, at: usize, count: usize) -> usize {
    let start = line(text, at).start;
    (0..count).fold(start, |start, _| line(text, start.saturating_sub(1)).start)
}

pub(super) fn is_blank_at(text: &str, at: usize) -> bool {
    letter(text, at).is_none_or(|letter| kind(letter, false) == Kind::Blank)
}

/// Whether a line without anything starts here.
fn is_empty_line(text: &str, at: usize) -> bool {
    line(text, at) == (at..at)
}

/// The start of the next word, or an empty line, which counts as one.
fn next_word(text: &str, from: usize, is_big: bool) -> usize {
    let mut at = from;
    if let Some(first) = letter(text, at).map(|letter| kind(letter, is_big))
        && first != Kind::Blank
    {
        at = end_of_kind(text, at, first, is_big);
    }
    while let Some(blank) = letter(text, at).filter(|x| kind(x, is_big) == Kind::Blank) {
        if at > from && is_empty_line(text, at) {
            break;
        }
        at += blank.len();
    }
    at
}

/// Behind all letters of this kind.
fn end_of_kind(text: &str, from: usize, of: Kind, is_big: bool) -> usize {
    let mut letters = text[from..].grapheme_indices(true);
    let end = letters.find(|(_, letter)| kind(letter, is_big) != of);
    end.map_or(text.len(), |(at, _)| from + at)
}

/// The first of the letters of this kind that end here.
fn start_of_kind(text: &str, end: usize, of: Kind, is_big: bool) -> usize {
    let letters = text[..end].grapheme_indices(true).rev();
    let same = letters.take_while(|(_, letter)| kind(letter, is_big) == of);
    same.last().map_or(end, |(at, _)| at)
}

fn previous_word(text: &str, from: usize, is_big: bool) -> usize {
    let mut at = from;
    while let Some((before, letter)) = letter_before(text, at) {
        let kind = kind(letter, is_big);
        if kind != Kind::Blank {
            return start_of_kind(text, at, kind, is_big);
        }
        at = before;
        if is_empty_line(text, at) {
            break;
        }
    }
    at
}

/// The last letter of the word that ends next. `may_stay` if that can be this one.
fn end_of_word(text: &str, from: usize, may_stay: bool, is_big: bool) -> usize {
    let mut at = if may_stay { from } else { next(text, from) };
    while let Some(blank) = letter(text, at).filter(|x| kind(x, is_big) == Kind::Blank) {
        at += blank.len();
    }
    let word = letter(text, at).map(|letter| kind(letter, is_big));
    let end = word.map_or(at, |kind| end_of_kind(text, at, kind, is_big));
    previous(text, end)
}

/// The end of this word, and of those behind it.
pub(super) fn end_of_words(text: &str, from: usize, count: usize, is_big: bool) -> Move {
    let first = end_of_word(text, from, true, is_big);
    let to = (1..count).fold(first, |at, _| end_of_word(text, at, false, is_big));
    Move {
        to,
        reach: Reach::With,
    }
}

/// A word goes up to the end of its line, not to the first word of the next one.
pub(super) fn before_line_break(text: &str, from: usize, to: usize) -> usize {
    let blank = from + text[from..to].trim_end().len();
    text[blank..to].find('\n').map_or(to, |end| blank + end)
}

/// What `iw` and `aw` mean: the word around this place, and with `aw` the space beside it. With
/// a number also what follows, but not further than the line.
pub(super) fn whole_words(text: &str, at: usize, key: &str, count: usize) -> Option<Range<usize>> {
    let (with_space, is_big) = match key {
        "iw" => (false, false),
        "iW" => (false, true),
        "aw" => (true, false),
        "aW" => (true, true),
        _ => return None,
    };
    let line = line(text, at);
    let kind_at = |at| {
        let letter = letter(text, at).filter(|_| at < line.end);
        letter.map(|letter| kind(letter, is_big))
    };
    let run = |at| {
        let end = kind_at(at).map(|kind| end_of_kind(text, at, kind, is_big));
        end.map_or(at, |end| end.min(line.end))
    };
    let Some(here) = kind_at(at) else {
        return Some(at..at);
    };
    let start = start_of_kind(text, at, here, is_big).max(line.start);
    if !with_space {
        return Some(start..(0..count).fold(at, |end, _| run(end)));
    }
    let mut end = at;
    let mut has_space = here == Kind::Blank;
    for _ in 0..count {
        end = run(end);
        if here == Kind::Blank {
            end = run(end);
        } else {
            has_space = kind_at(end) == Some(Kind::Blank);
            end = if has_space { run(end) } else { end };
        }
    }
    let start = if has_space {
        start
    } else {
        start_of_kind(text, start, Kind::Blank, is_big).max(line.start)
    };
    Some(start..end)
}

/// Whether this is `f`, `F`, `t` or `T` with a letter.
pub(super) fn is_find(key: &str) -> bool {
    key.len() > 1 && key.starts_with(['f', 'F', 't', 'T'])
}

/// Where such a key leads. `None` if the line has no such letter in this direction.
pub(super) fn find(text: &str, from: usize, key: &str, count: usize) -> Option<Move> {
    let mut letters = key.chars();
    let sign = letters.next()?;
    let wanted = letters.as_str();
    let line = line(text, from);
    let is_it = |(at, letter): (usize, &str)| (letter == wanted).then_some(at);
    let nth = count.saturating_sub(1);
    let there = if sign.is_lowercase() {
        let start = right(text, from);
        let behind = text[start..line.end].grapheme_indices(true);
        behind.filter_map(is_it).nth(nth).map(|at| start + at)
    } else {
        let before = text[line.start..from].grapheme_indices(true).rev();
        before.filter_map(is_it).nth(nth).map(|at| line.start + at)
    };
    there.map(|at| match sign {
        'f' => Move {
            to: at,
            reach: Reach::With,
        },
        't' => Move {
            to: previous(text, at),
            reach: Reach::With,
        },
        'F' => Move {
            to: at,
            reach: Reach::Before,
        },
        _ => Move {
            to: next(text, at),
            reach: Reach::Before,
        },
    })
}

fn is_blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// Up to the start of a line means up to the end of the one before, so that the two don't
/// become one. The error is whole lines, if nothing stands before the start.
pub(super) fn without_last_break(
    text: &str,
    start: usize,
    end: usize,
) -> Result<Range<usize>, Range<usize>> {
    let first = line(text, start);
    let is_over_lines = end > first.end && line(text, end).start == end;
    if !is_over_lines {
        return Ok(start..end);
    }
    if is_blank(&text[first.start..start]) {
        return Err(first.start..end - 1);
    }
    Ok(start..end - 1)
}

/// Whether these letters are all that several lines have.
pub(super) fn are_whole_lines(text: &str, letters: &Range<usize>) -> bool {
    let first = line(text, letters.start);
    let last = line(text, letters.end);
    letters.end > first.end
        && is_blank(&text[first.start..letters.start])
        && is_blank(&text[letters.end..last.end])
}

/// The next empty line in this direction, or the end of the text.
fn paragraph(text: &str, from: usize, is_down: bool) -> usize {
    let step = |at| {
        if is_down {
            lines_below(text, at, 1)
        } else {
            lines_above(text, at, 1)
        }
    };
    let mut at = line(text, from).start;
    let mut has_left = false;
    loop {
        let there = step(at);
        if there == at {
            return if is_down { text.len() } else { 0 };
        }
        has_left |= !is_empty_line(text, at);
        at = there;
        if has_left && is_empty_line(text, at) {
            return at;
        }
    }
}

/// `None` if the key is no move. Up and down are the text field's, which knows the rows.
pub(super) fn go(text: &str, from: usize, key: &str, times: Option<usize>) -> Option<Move> {
    let count = times.unwrap_or(1);
    let line = line(text, from);
    let again = |step: &dyn Fn(usize) -> usize| (0..count).fold(from, |at, _| step(at));
    let (to, reach) = match key {
        "h" => (again(&|at| left(text, at)), Reach::Before),
        "l" => (again(&|at| right(text, at)), Reach::Before),
        "w" | "W" => (again(&|at| next_word(text, at, key == "W")), Reach::Words),
        "b" | "B" => (
            again(&|at| previous_word(text, at, key == "B")),
            Reach::Before,
        ),
        "e" | "E" => (
            again(&|at| end_of_word(text, at, false, key == "E")),
            Reach::With,
        ),
        "0" => (line.start, Reach::Before),
        "^" => (first_letter(text, line.start), Reach::Before),
        "$" => (
            self::line(text, lines_below(text, from, count - 1)).end,
            Reach::ToEnd,
        ),
        // As in Vim, the number is the line to go to.
        "gg" => (nth_line(text, count), Reach::Lines),
        "G" => (nth_line(text, times.unwrap_or(usize::MAX)), Reach::Lines),
        "}" => (again(&|at| paragraph(text, at, true)), Reach::Before),
        "{" => (again(&|at| paragraph(text, at, false)), Reach::Before),
        _ => return None,
    };
    Some(Move { to, reach })
}

/// The first letter of this line, or of the last one.
fn nth_line(text: &str, number: usize) -> usize {
    let mut starts = text.match_indices('\n').map(|(at, _)| at + 1);
    let start = match number.saturating_sub(1) {
        0 => 0,
        below => {
            let there = starts.clone().nth(below - 1);
            there.or_else(|| starts.next_back()).unwrap_or(0)
        }
    };
    first_letter(text, start)
}
