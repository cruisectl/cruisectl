//! Vim's keys in a text, as long as the user isn't typing: moving, deleting, copying and
//! undoing. Everything stays in the text field; what sends or closes a form is only named.

mod moves;

use std::ops::Range;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use self::moves::{Move, Reach};
use super::Area;
use crate::ui::screens::prompt::input::typed_character;

/// More changes than that aren't taken back.
const MOST_STEPS: usize = 100;
/// More often than that, nothing is done.
const MOST_TIMES: usize = 999;
/// Pasting more than that by a number was hardly meant, and the screen would stand still.
const MOST_BYTES: usize = 200_000;
const TOO_LONG: &str = "That would be too long.";
const NOTHING_CUT: &str = "Nothing is deleted or copied yet.";
const NOTHING_TO_UNDO: &str = "There is nothing to undo.";
const NOTHING_TO_REDO: &str = "There is nothing to redo.";

/// What a key means to the form around the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) enum VimWish {
    Nothing,
    /// Why nothing happened.
    Say(&'static str),
    /// The key has no meaning.
    Unknown,
    /// A `:`, behind which a command follows.
    Command,
    /// `ZZ`
    Send,
    /// `ZQ`
    Drop,
    /// An `Esc` with nothing left to end.
    Close,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Vim {
    is_navigating: bool,
    /// What was pressed of a command that goes on, such as `2d`.
    keys: String,
    /// The column that `j` and `k` go back to after a short line.
    column: Option<usize>,
    cut: Cut,
    /// Before the changes, the last one at the end.
    undos: Vec<Version>,
    redos: Vec<Version>,
    /// Where the typing began that goes on.
    typed_from: Version,
}

#[derive(Clone, Debug, Default)]
struct Cut {
    text: String,
    has_lines: bool,
}

/// The text at one time.
#[derive(Clone, Debug, Default)]
struct Version {
    text: String,
    cursor: usize,
}

/// What is done with a part of the text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Deed {
    Delete,
    Change,
    Copy,
}

/// What was pressed, taken apart.
enum Typed<'a> {
    /// More has to follow.
    Unfinished,
    Whole {
        deed: Option<Deed>,
        times: Option<usize>,
        key: &'a str,
    },
}

enum Part {
    Letters(Range<usize>),
    /// From the start of the first line to the end of the last one, without its line break.
    Lines(Range<usize>),
}

impl Vim {
    pub fn new(text: &str) -> Self {
        Self {
            typed_from: Version {
                text: text.into(),
                cursor: text.len(),
            },
            ..Self::default()
        }
    }
}

/// `2d3w` is a deed with `w`, six times.
fn taken_apart(keys: &str) -> Typed<'_> {
    let (before, rest) = number(keys);
    let deed = match rest.chars().next() {
        Some('d') => Some(Deed::Delete),
        Some('c') => Some(Deed::Change),
        Some('y') => Some(Deed::Copy),
        _ => None,
    };
    let (behind, key) = match deed {
        Some(_) => number(&rest[1..]),
        None => (None, rest),
    };
    let goes_on = match key {
        "" | "g" => true,
        "i" | "a" => deed.is_some(),
        "r" | "Z" => deed.is_none(),
        _ => false,
    };
    if goes_on {
        return Typed::Unfinished;
    }
    let times = match (before, behind) {
        (None, None) => None,
        (one, other) => Some((one.unwrap_or(1) * other.unwrap_or(1)).min(MOST_TIMES)),
    };
    Typed::Whole { deed, times, key }
}

/// The number at the start. A `0` there is a key of its own.
fn number(keys: &str) -> (Option<usize>, &str) {
    let end = keys.find(|c: char| !c.is_ascii_digit());
    let (digits, rest) = keys.split_at(end.unwrap_or(keys.len()));
    if digits.is_empty() || digits.starts_with('0') {
        return (None, keys);
    }
    let number = digits.parse().unwrap_or(MOST_TIMES).min(MOST_TIMES);
    (Some(number), rest)
}

/// The letter that does the same as this key.
fn letter_for(event: KeyEvent) -> Option<char> {
    Some(match event.code {
        KeyCode::Left | KeyCode::Backspace => 'h',
        KeyCode::Right | KeyCode::Char(' ') => 'l',
        KeyCode::Up => 'k',
        KeyCode::Down => 'j',
        KeyCode::Home => '0',
        KeyCode::End => '$',
        KeyCode::Delete => 'x',
        KeyCode::Char(c) => typed_character(c, event.modifiers)?,
        _ => return None,
    })
}

impl Area {
    pub fn is_navigating(&self) -> bool {
        self.vim.is_navigating
    }

    /// What was pressed of a command that goes on.
    pub fn unfinished(&self) -> &str {
        &self.vim.keys
    }

    /// From now on, letters are commands.
    pub fn end_typing(&mut self) {
        let from = std::mem::take(&mut self.vim.typed_from);
        self.note_change(from);
        self.vim.is_navigating = true;
        self.vim.column = None;
        self.cursor = moves::left(&self.text, self.cursor);
    }

    /// From now on, letters are text.
    pub fn begin_typing(&mut self) {
        let now = self.version();
        self.type_from(now);
    }

    /// The same, where one step back also takes back what led to it.
    fn type_from(&mut self, version: Version) {
        self.vim.keys.clear();
        self.vim.is_navigating = false;
        self.vim.typed_from = version;
    }

    /// Puts another text in the place of this one. That can be undone.
    pub fn replace_all(&mut self, text: String) {
        let before = self.version();
        self.cursor = text.len();
        self.text = text;
        self.note_change(before);
        if self.is_navigating() {
            self.stay_on_letter();
        } else {
            self.begin_typing();
        }
    }

    /// Puts in what the user pasted while letters are commands.
    pub fn paste(&mut self, text: &str) {
        let before = self.version();
        self.vim.keys.clear();
        self.insert(text);
        self.note_change(before);
        self.stay_on_letter();
    }

    fn version(&self) -> Version {
        Version {
            text: self.text.clone(),
            cursor: self.cursor,
        }
    }

    /// Keeps how it was before, if the text is another one now.
    fn note_change(&mut self, before: Version) {
        if before.text == self.text {
            return;
        }
        let vim = &mut self.vim;
        vim.redos.clear();
        vim.undos.push(before);
        let too_many = vim.undos.len().saturating_sub(MOST_STEPS);
        vim.undos.drain(..too_many);
    }

    /// The cursor is on a letter, and never behind the last one of a line.
    fn stay_on_letter(&mut self) {
        let line = moves::line(&self.text, self.cursor);
        if self.cursor == line.end {
            self.cursor = moves::left(&self.text, self.cursor);
        }
    }

    /// A key while letters are commands.
    pub fn on_command_key(&mut self, event: KeyEvent) -> VimWish {
        let column = self.vim.column.take();
        match event.code {
            KeyCode::Esc if self.vim.keys.is_empty() => return VimWish::Close,
            KeyCode::Esc => {
                self.vim.keys.clear();
                return VimWish::Nothing;
            }
            KeyCode::Enter if self.vim.keys.is_empty() => {
                self.begin_typing();
                return VimWish::Nothing;
            }
            _ => {}
        }
        if let Some(rows) = self.rows_of_page(event) {
            self.vim.keys.clear();
            self.go_rows(rows, column);
            return VimWish::Nothing;
        }
        let is_ctrl = event.modifiers == KeyModifiers::CONTROL;
        if is_ctrl && event.code == KeyCode::Char('r') {
            self.vim.keys.clear();
            return self.redo();
        }
        // Behind an `r`, each key is the new letter.
        let letter = match event.code {
            KeyCode::Char(c) if self.vim.keys.ends_with('r') => typed_character(c, event.modifiers),
            _ => letter_for(event),
        };
        let Some(letter) = letter else {
            self.vim.keys.clear();
            return VimWish::Unknown;
        };
        self.vim.keys.push(letter);
        let keys = std::mem::take(&mut self.vim.keys);
        match taken_apart(&keys) {
            Typed::Unfinished => {
                self.vim.keys = keys;
                self.vim.column = column;
                VimWish::Nothing
            }
            Typed::Whole {
                deed: Some(deed),
                times,
                key,
            } => self.on_part(deed, times, key),
            Typed::Whole { times, key, .. } => self.on_whole(times, key, column),
        }
    }

    /// How far the keys go that turn pages.
    fn rows_of_page(&self, event: KeyEvent) -> Option<isize> {
        let is_ctrl = event.modifiers == KeyModifiers::CONTROL;
        let page = isize::try_from(self.height.get()).unwrap_or(1).max(1);
        let half = (page / 2).max(1);
        match event.code {
            KeyCode::Char('d') if is_ctrl => Some(half),
            KeyCode::Char('u') if is_ctrl => Some(-half),
            KeyCode::Char('f') if is_ctrl => Some(page),
            KeyCode::Char('b') if is_ctrl => Some(-page),
            KeyCode::PageDown => Some(page),
            KeyCode::PageUp => Some(-page),
            _ => None,
        }
    }

    /// Through the rows on the screen, because a line is often a whole paragraph.
    fn go_rows(&mut self, by: isize, column: Option<usize>) {
        let now = self.place();
        let column = column.unwrap_or(now.column);
        let last = self.rows().len() - 1;
        self.point(now.row.saturating_add_signed(by).min(last), column);
        self.stay_on_letter();
        self.vim.column = Some(column);
    }

    /// A command without a deed.
    fn on_whole(&mut self, times: Option<usize>, key: &str, column: Option<usize>) -> VimWish {
        let count = times.unwrap_or(1);
        let rows = isize::try_from(count).unwrap_or(1);
        let line = moves::line(&self.text, self.cursor);
        match key {
            "j" => self.go_rows(rows, column),
            "k" => self.go_rows(-rows, column),
            "i" => self.begin_typing(),
            "a" => self.type_at(moves::right(&self.text, self.cursor)),
            "I" => self.type_at(moves::first_letter(&self.text, line.start)),
            "A" => self.type_at(line.end),
            "o" => self.open_line(line.end, line.end + 1),
            "O" => self.open_line(line.start, line.start),
            "x" => return self.on_part(Deed::Delete, times, "l"),
            "X" => return self.on_part(Deed::Delete, times, "h"),
            "D" => return self.on_part(Deed::Delete, times, "$"),
            "s" => return self.on_part(Deed::Change, times, "l"),
            "S" => return self.on_part(Deed::Change, times, "c"),
            "C" => return self.on_part(Deed::Change, times, "$"),
            "Y" => return self.on_part(Deed::Copy, times, "y"),
            "p" | "P" => return self.put(count, key == "p"),
            "u" => return self.undo(count),
            ":" => return VimWish::Command,
            "ZZ" => return VimWish::Send,
            "ZQ" => return VimWish::Drop,
            _ => {
                if let Some(new) = key.strip_prefix('r') {
                    self.replace_letters(count, new);
                } else if let Some(there) = moves::go(&self.text, self.cursor, key, times) {
                    self.cursor = there.to;
                    self.stay_on_letter();
                    // Up and down stay at the end of the lines.
                    self.vim.column = (key == "$").then_some(usize::MAX);
                } else {
                    return VimWish::Unknown;
                }
            }
        }
        VimWish::Nothing
    }

    fn type_at(&mut self, at: usize) {
        self.cursor = at;
        self.begin_typing();
    }

    fn open_line(&mut self, at: usize, cursor: usize) {
        let before = self.version();
        self.text.insert(at, '\n');
        self.cursor = cursor;
        self.type_from(before);
    }

    fn replace_letters(&mut self, count: usize, new: &str) {
        let end = moves::letters_right(&self.text, self.cursor, count);
        // As in Vim, nothing happens if there aren't so many.
        let Some(end) = end else {
            return;
        };
        let before = self.version();
        let start = self.cursor;
        self.text.replace_range(start..end, &new.repeat(count));
        self.cursor = start + new.len() * (count - 1);
        self.note_change(before);
    }

    /// Deletes, changes or copies what the move goes over.
    fn on_part(&mut self, deed: Deed, times: Option<usize>, key: &str) -> VimWish {
        let is_line = matches!(
            (deed, key),
            (Deed::Delete, "d") | (Deed::Change, "c") | (Deed::Copy, "y")
        );
        let part = if is_line {
            let below = times.unwrap_or(1).saturating_sub(1);
            Some(self.lines(
                self.cursor,
                moves::lines_below(&self.text, self.cursor, below),
            ))
        } else {
            match self.part(deed, times, key) {
                Ok(part) => part,
                Err(wish) => return wish,
            }
        };
        if let Some(part) = part {
            self.take(deed, &part);
        }
        VimWish::Nothing
    }

    /// `None` if there is nothing in this direction, and an error if the key is no move.
    fn part(&self, deed: Deed, times: Option<usize>, key: &str) -> Result<Option<Part>, VimWish> {
        let (text, from) = (&self.text, self.cursor);
        let count = times.unwrap_or(1);
        if let Some(word) = moves::whole_word(text, from, key) {
            return Ok(Some(Part::Letters(word)));
        }
        match key {
            "j" => {
                let below = moves::lines_below(text, from, count);
                let has_all = text[from..below].matches('\n').count() == count;
                return Ok(has_all.then(|| self.lines(from, below)));
            }
            "k" => {
                let above = moves::lines_above(text, from, count);
                let has_all = text[above..from].matches('\n').count() == count;
                return Ok(has_all.then(|| self.lines(above, from)));
            }
            _ => {}
        }
        let is_on_word = !moves::is_blank_at(text, from);
        let there = match key {
            // It leaves the space behind the word, as it does in Vim.
            "w" | "W" if deed == Deed::Change && is_on_word => {
                Some(moves::end_of_words(text, from, count, key == "W"))
            }
            _ => moves::go(text, from, key, times),
        };
        let Move { to, reach } = there.ok_or(VimWish::Unknown)?;
        let letters = match reach {
            Reach::Lines => return Ok(Some(self.lines(from.min(to), from.max(to)))),
            Reach::With => from.min(to)..moves::next(text, from.max(to)),
            Reach::Before => from.min(to)..from.max(to),
            Reach::Words => from..moves::before_line_break(text, from, to),
        };
        Ok(Some(Part::Letters(letters)))
    }

    /// The lines from this place to that one.
    fn lines(&self, first: usize, last: usize) -> Part {
        let start = moves::line(&self.text, first).start;
        Part::Lines(start..moves::line(&self.text, last).end)
    }

    fn take(&mut self, deed: Deed, part: &Part) {
        let before = self.version();
        let (Part::Letters(range) | Part::Lines(range)) = part;
        let has_lines = matches!(part, Part::Lines(_));
        if has_lines || !range.is_empty() {
            self.vim.cut = Cut {
                text: self.text[range.clone()].into(),
                has_lines,
            };
        }
        match (deed, part) {
            (Deed::Copy, Part::Letters(_)) => self.cursor = range.start,
            // The cursor only leaves its line for one above.
            (Deed::Copy, Part::Lines(_)) => {
                let line = moves::line(&self.text, self.cursor);
                if range.start < line.start {
                    self.cursor = range.start;
                }
            }
            (Deed::Delete, Part::Lines(_)) => {
                // The line break goes too: the one behind, or before the last line.
                let has_next = range.end < self.text.len();
                let start = range.start.saturating_sub(usize::from(!has_next));
                let end = range.end + usize::from(has_next);
                self.text.replace_range(start..end, "");
                let here = moves::line(&self.text, range.start.min(self.text.len()));
                self.cursor = moves::first_letter(&self.text, here.start);
            }
            (Deed::Delete | Deed::Change, _) => {
                self.text.replace_range(range.clone(), "");
                self.cursor = range.start;
            }
        }
        if deed == Deed::Change {
            self.type_from(before);
        } else {
            self.stay_on_letter();
            self.note_change(before);
        }
    }

    /// Puts in what was deleted or copied last.
    fn put(&mut self, count: usize, is_behind: bool) -> VimWish {
        let Cut { text, has_lines } = self.vim.cut.clone();
        if text.is_empty() && !has_lines {
            return VimWish::Say(NOTHING_CUT);
        }
        if count > 1 && text.len() * count > MOST_BYTES {
            return VimWish::Say(TOO_LONG);
        }
        let before = self.version();
        let line = moves::line(&self.text, self.cursor);
        if has_lines && is_behind {
            self.text
                .insert_str(line.end, &format!("\n{text}").repeat(count));
            self.cursor = moves::first_letter(&self.text, line.end + 1);
        } else if has_lines {
            self.text
                .insert_str(line.start, &format!("{text}\n").repeat(count));
            self.cursor = moves::first_letter(&self.text, line.start);
        } else {
            let at = if is_behind {
                moves::right(&self.text, self.cursor)
            } else {
                self.cursor
            };
            let new = text.repeat(count);
            self.text.insert_str(at, &new);
            self.cursor = moves::previous(&self.text, at + new.len());
        }
        self.stay_on_letter();
        self.note_change(before);
        VimWish::Nothing
    }

    fn undo(&mut self, count: usize) -> VimWish {
        for step in 0..count {
            let Some(version) = self.vim.undos.pop() else {
                return if step == 0 {
                    VimWish::Say(NOTHING_TO_UNDO)
                } else {
                    VimWish::Nothing
                };
            };
            let now = self.version();
            self.vim.redos.push(now);
            self.go_to_version(version);
        }
        VimWish::Nothing
    }

    fn redo(&mut self) -> VimWish {
        let Some(version) = self.vim.redos.pop() else {
            return VimWish::Say(NOTHING_TO_REDO);
        };
        let now = self.version();
        self.vim.undos.push(now);
        self.go_to_version(version);
        VimWish::Nothing
    }

    fn go_to_version(&mut self, version: Version) {
        Version {
            text: self.text,
            cursor: self.cursor,
        } = version;
        self.stay_on_letter();
    }
}
