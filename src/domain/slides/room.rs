//! How much text fits on a slide. No program that shows the slides says so before, and some
//! let the text run out at the bottom.
//!
//! The numbers are those of Pandoc's own look, with a little less in each line. A template
//! with big letters can still have less room.

use crate::columns::{start, width};

/// A paragraph or an entry of a list also needs a quarter of a line after it.
const LINE: usize = 4;
const GAP: usize = 1;
const CUT: &str = "…";

/// In at most so many columns. It ends with a whole word, unless too little would be left: an
/// address is one long word, and some languages write no spaces.
pub(super) fn shortened(text: &str, limit: usize) -> String {
    if width(text) <= limit {
        return text.into();
    }
    let kept = start(text, limit.saturating_sub(width(CUT)));
    let is_whole = text[kept.len()..].starts_with(' ');
    let words = kept.rsplit_once(' ').map(|(words, _)| words);
    let words = words.filter(|words| !is_whole && width(words) * 2 >= limit);
    let kept = words.unwrap_or(kept);
    format!("{}{CUT}", kept.trim_end())
}

/// What is left of a slide or of one of its columns.
#[derive(Clone, Copy, Debug)]
pub(super) struct SlideRoom {
    /// In columns of a terminal, which is close enough for other letters too.
    width: usize,
    /// In quarters of a line.
    left: usize,
}

pub(super) struct FittingList {
    pub shown: Vec<String>,
    /// How many of these are there from start to end.
    pub whole: usize,
    pub hidden: usize,
}

impl SlideRoom {
    pub const WHOLE: Self = Self {
        width: 48,
        left: 36,
    };
    /// The letters are smaller there.
    pub const HALF: Self = Self {
        width: 24,
        left: 40,
    };

    /// Two lines in big letters. More of them run into the text below.
    pub const TITLE: Self = Self {
        width: 36,
        left: 2 * LINE + GAP,
    };

    pub fn fits(mut self, text: &str) -> bool {
        self.take(text)
    }

    /// Takes the room for a paragraph, if it is there.
    pub fn take(&mut self, text: &str) -> bool {
        let needed = self.needed(text);
        let has_room = needed <= self.left;
        if has_room {
            self.left -= needed;
        }
        has_room
    }

    /// The paragraph, or its start if only that fits, in at most so many lines. `None` if not
    /// even one line is left.
    pub fn take_start(&mut self, text: &str, most: usize) -> Option<String> {
        let lines = most.min(self.left.saturating_sub(GAP) / LINE);
        let is_short = |text: &String| self.lines(text) <= lines;
        // The space at the end of a line takes no room. A word that goes to the next line
        // leaves a gap, so it can be less than this.
        let limits = (1..=(self.width + 1) * lines).rev();
        let start = limits.map(|limit| shortened(text, limit)).find(is_short)?;
        self.take(&start).then_some(start)
    }

    /// Those entries that fit. There is always room to say how many more there are. If the
    /// first one is too long, its start is there.
    pub fn take_list(&mut self, entries: &[String], most: usize) -> FittingList {
        let mut shown: Vec<String> = Vec::new();
        for entry in entries.iter().take(most) {
            let is_last = shown.len() + 1 == entries.len();
            let mut room = self.without_more(!is_last);
            if !room.take(entry) {
                break;
            }
            self.take(entry);
            shown.push(entry.clone());
        }
        let whole = shown.len();
        if let (0, Some(first)) = (whole, entries.first()) {
            let mut room = self.without_more(entries.len() > 1);
            shown.extend(room.take_start(first, usize::MAX));
        }
        FittingList {
            hidden: entries.len() - shown.len(),
            shown,
            whole,
        }
    }

    /// Whether there are more entries takes a line too.
    fn without_more(self, has_more: bool) -> Self {
        let more = if has_more { LINE + GAP } else { 0 };
        Self {
            left: self.left.saturating_sub(more),
            ..self
        }
    }

    fn needed(&self, text: &str) -> usize {
        self.lines(text) * LINE + GAP
    }

    /// Words stay whole, unless one is longer than a line. That one starts a new line. If it is
    /// an address, it is broken after its signs first, so its lines aren't full.
    fn lines(&self, text: &str) -> usize {
        let (mut lines, mut used) = (1, 0);
        for word in text.split_whitespace() {
            if used > 0 && used + 1 + width(word) > self.width {
                lines += 1;
                used = 0;
            }
            used += usize::from(used > 0);
            for part in word.split_inclusive(['/', '-']) {
                let part = width(part);
                if used + part <= self.width {
                    used += part;
                    continue;
                }
                lines += usize::from(used > 0) + part.saturating_sub(1) / self.width;
                used = part.saturating_sub(1) % self.width + 1;
            }
        }
        lines
    }
}
