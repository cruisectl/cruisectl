//! Splits a guide into its entries. Only a whole one can go: what is left of half an entry can
//! say something else.

use std::ops::Range;

use super::GuideEntry;

/// Lines that belong together: an entry of a list without what is further in, a heading, or a
/// paragraph.
pub(super) struct Passage {
    /// By their places, from 0.
    lines: Range<usize>,
    /// How far in it begins.
    indent: usize,
    mark: Option<Mark>,
    /// In one line and without the mark.
    pub words: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Heading,
    Bullet,
    Number,
}

impl Mark {
    /// With the rest of the line.
    fn of(line: &str) -> Option<(Self, &str)> {
        let (mark, rest) = line.split_once([' ', '\t']).unwrap_or((line, ""));
        let number = mark.strip_suffix(['.', ')']).unwrap_or_default();
        let is_number = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
        let mark = match mark {
            "-" | "*" | "+" => Self::Bullet,
            "#" | "##" | "###" | "####" | "#####" | "######" => Self::Heading,
            _ if is_number => Self::Number,
            _ => return None,
        };
        Some((mark, rest))
    }
}

impl Passage {
    fn new(at: usize, line: &str) -> Self {
        let text = line.trim();
        let (mark, words) = Mark::of(text).map_or((None, text), |(mark, rest)| (Some(mark), rest));
        Self {
            lines: at..at + 1,
            indent: line.len() - line.trim_start().len(),
            mark,
            words: words.trim().into(),
        }
    }

    fn add(&mut self, at: usize, line: &str) {
        self.lines.end = at + 1;
        self.words.extend([" ", line.trim()]);
    }

    /// Whether this line begins another passage right below this one.
    fn ends_before(&self, line: &str) -> bool {
        match Mark::of(line.trim()) {
            Some((Mark::Heading | Mark::Bullet, _)) => true,
            // A sentence can go on with a number, such as a year.
            Some((Mark::Number, _)) => {
                let is_first = line.trim().starts_with("1.") || line.trim().starts_with("1)");
                is_first || self.mark == Some(Mark::Number)
            }
            None => self.mark == Some(Mark::Heading),
        }
    }
}

pub(super) fn passages(text: &str) -> Vec<Passage> {
    let mut passages: Vec<Passage> = Vec::new();
    let mut goes_on = false;
    let mut fence = None;
    for (at, line) in text.lines().enumerate() {
        let last = passages.last_mut();
        if let Some(end) = fence {
            if closes(line, end) {
                fence = None;
            }
            // Whatever it looks like, in there it is code.
            if let Some(last) = last {
                last.add(at, line);
            }
            continue;
        }
        if line.trim().is_empty() {
            goes_on = false;
            continue;
        }
        fence = opens(line);
        match last.filter(|last| goes_on && !last.ends_before(line)) {
            Some(last) => last.add(at, line),
            None => passages.push(Passage::new(at, line)),
        }
        goes_on = true;
    }
    passages
}

/// The signs with which a block of code begins.
fn opens(line: &str) -> Option<&str> {
    let line = line.trim();
    let sign = line.chars().next().filter(|c| ['`', '~'].contains(c))?;
    let rest = line.trim_start_matches(sign);
    let signs = &line[..line.len() - rest.len()];
    // Three in the middle of a line are only a word in it.
    (signs.len() >= 3 && !rest.contains('`')).then_some(signs)
}

fn closes(line: &str, signs: &str) -> bool {
    let rest = line.trim().strip_prefix(signs);
    rest.is_some_and(|rest| rest.chars().all(|c| signs.starts_with(c)))
}

/// The lines of the entry that begins with this passage, with all that is further in below it.
fn whole(passages: &[Passage], nth: usize) -> Range<usize> {
    let first = &passages[nth];
    let below = passages[nth + 1..].iter();
    let below = below.take_while(|it| it.indent > first.indent);
    let last = below.last().unwrap_or(first);
    first.lines.start..last.lines.end
}

/// The entry that is exactly these lines. `None` if they are something else, or if what comes
/// next would then belong to something else.
pub(super) fn entry_of(text: &str, lines: Range<usize>) -> Option<GuideEntry> {
    let passages = passages(text);
    let mut all = 0..passages.len();
    let nth = all.find(|nth| whole(&passages, *nth) == lines)?;
    let passage = &passages[nth];
    let can_go = match passage.mark {
        Some(Mark::Heading) => false,
        Some(Mark::Bullet | Mark::Number) => true,
        // Further in, it goes on with the entry above it. Above a list, it says what the list
        // is about.
        None => {
            let mut below = passages[nth + 1..].iter();
            let next = below.find(|it| it.lines.start >= lines.end);
            let has_list = next.is_some_and(|it| it.mark.is_some_and(|it| it != Mark::Heading));
            passage.indent == 0 && !has_list
        }
    };
    let entry = GuideEntry::new(text, lines);
    let leads = entry
        .lines
        .last()
        .is_some_and(|it| it.trim().ends_with(':'));
    (can_go && !leads && !entry.has_odd_part()).then_some(entry)
}

/// The entry that this line belongs to. `None` for an empty line and for a heading.
pub(super) fn entry_at(text: &str, at: usize) -> Option<GuideEntry> {
    let passages = passages(text);
    let nth = passages.iter().position(|it| it.lines.contains(&at))?;
    let is_heading = passages[nth].mark == Some(Mark::Heading);
    let entry = GuideEntry::new(text, whole(&passages, nth));
    (!is_heading && says_something(&entry.lines.concat())).then_some(entry)
}

impl GuideEntry {
    fn new(text: &str, lines: Range<usize>) -> Self {
        let own = text.lines().skip(lines.start).take(lines.len());
        Self {
            first: lines.start + 1,
            lines: own.map(String::from).collect(),
        }
    }

    /// Whether a line makes a heading of the one above it or closes the settings of the file, or
    /// a comment only begins or only ends in here.
    fn has_odd_part(&self) -> bool {
        let is_line = |line: &String| {
            let line = line.trim();
            !line.is_empty()
                && ["=", "-"]
                    .iter()
                    .any(|sign| line.replace(sign, "").is_empty())
        };
        let text = self.lines.join("\n");
        let is_half = text.matches("<!--").count() != text.matches("-->").count();
        is_half || self.lines.iter().any(is_line)
    }

    /// In one line, without its mark.
    pub(super) fn words(&self) -> String {
        let text = in_one_line(self.lines.iter().map(String::as_str));
        let words = Mark::of(&text).map_or(text.as_str(), |(_, rest)| rest);
        words.trim_end_matches('.').to_lowercase()
    }

    pub(super) fn numbers(&self) -> Range<usize> {
        self.first..self.first + self.lines.len()
    }
}

pub(super) fn says_something(line: &str) -> bool {
    line.contains(char::is_alphanumeric)
}

pub(super) fn in_one_line<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    let words = lines.into_iter().flat_map(str::split_whitespace);
    words.collect::<Vec<_>>().join(" ")
}

/// The same lines without the empty ones before and after them.
pub(super) fn without_empty(text: &str, lines: Range<usize>) -> Range<usize> {
    let is_empty = |line: &&str| line.trim().is_empty();
    let own: Vec<&str> = text.lines().skip(lines.start).take(lines.len()).collect();
    let before = own.iter().copied().take_while(is_empty).count();
    let after = own.iter().rev().copied().take_while(is_empty).count();
    lines.start + before..lines.end.saturating_sub(after)
}
