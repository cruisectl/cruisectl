//! What others said about the lines of a change, below these lines.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::Timestamp;
use ratatui::text::{Line, Span};

use super::doc::{Doc, GAP};
use super::review::{is_settled, who};
use super::shorten::Long;
use super::words::{age, count};
use crate::domain::{
    BAR, ChangeBody, FileChange, Person, Remark, Row, RowKind, Talk, Thread, ThreadKind,
};
use crate::ui::signs;
use crate::ui::text::{clean, width};
use crate::ui::theme::Tone;

const INDENT: usize = 4;
/// So many rows of a comment stand between the code. The rest is in the Review tab.
const MOST_ROWS: usize = 8;
/// Of a longer conversation, how it began and how it ended.
const LAST_REMARKS: usize = 3;
const GOES_ON: &str = "This goes on. Press Enter to read all of it in the Review tab.";
const NO_TEXT: &str = "Without a text.";

/// Who reads it, and when.
#[derive(Clone, Copy)]
pub struct Reader<'a> {
    pub me: Option<&'a Person>,
    pub now: Timestamp,
}

/// The conversations about lines, by the path of the file. There can be thousands of both.
pub struct ByFile<'a>(HashMap<&'a str, Vec<&'a Thread>>);

impl<'a> ByFile<'a> {
    pub fn new(talk: &'a Talk) -> Self {
        let mut files: HashMap<_, Vec<_>> = HashMap::new();
        let about_lines = talk.threads.iter();
        for thread in about_lines.filter(|thread| thread.kind == ThreadKind::Lines) {
            // Without a path, it belongs to no file.
            let path = thread.place.as_ref().map_or("", |place| &place.path);
            files.entry(path).or_default().push(thread);
        }
        Self(files)
    }

    fn about(&self, file: &FileChange) -> &[&'a Thread] {
        let threads = self.0.get(&*clean(&file.path));
        threads.map_or(&[], Vec::as_slice)
    }

    /// How many are about files that aren't among these.
    pub fn beside<'b>(&self, files: impl Iterator<Item = &'b FileChange>) -> usize {
        let files: HashSet<_> = files.map(|file| clean(&file.path)).collect();
        let others = self.0.iter().filter(|(path, _)| !files.contains(**path));
        others.map(|(_, threads)| threads.len()).sum()
    }
}

/// The conversations about one file.
#[derive(Default)]
pub struct Said<'a> {
    /// By the places of the part and the line in the lists of the file.
    at_lines: BTreeMap<(usize, usize), Vec<&'a Thread>>,
    /// About the whole file, or a line that isn't shown.
    elsewhere: Vec<&'a Thread>,
    /// About lines that have changed since.
    outdated: Vec<&'a Thread>,
    /// About a line that isn't shown, and nobody waits for them any more.
    done: Vec<&'a Thread>,
}

impl<'a> Said<'a> {
    /// `is_new` says that the file has only what is new. The numbers of its removed lines
    /// are those of another version then.
    pub fn about(file: &FileChange, talk: &ByFile<'a>, is_new: bool) -> Self {
        let mut said = Self::default();
        for &thread in talk.about(file) {
            if thread.is_outdated {
                said.outdated.push(thread);
            } else if let Some(place) = place_in(file, thread, is_new) {
                said.at_lines.entry(place).or_default().push(thread);
            } else if is_settled(thread) && line_of(thread).is_some() {
                said.done.push(thread);
            } else {
                said.elsewhere.push(thread);
            }
        }
        said
    }

    /// How many conversations somebody still waits in.
    pub fn open(&self) -> usize {
        let at_lines = self.at_lines.values().flatten();
        let all = at_lines.chain(&self.elsewhere).chain(&self.outdated);
        all.filter(|thread| !is_settled(thread)).count()
    }

    /// What has no line of its own.
    pub fn draw_above(&self, doc: &mut Doc, reader: Reader) {
        for thread in &self.elsewhere {
            let place = match line_of(thread) {
                Some(line) => format!("Line {line}, which isn't shown here"),
                None => "The whole file".into(),
            };
            draw(doc, thread, Some(&place), reader);
        }
        count_of(
            doc,
            &self.outdated,
            "about lines that have changed since. The Review tab has all comments.",
        );
        count_of(
            doc,
            &self.done,
            "settled, about lines that aren't shown here.",
        );
    }

    pub fn draw_below(&self, doc: &mut Doc, hunk: usize, line: usize, reader: Reader) {
        for thread in self.at_lines.get(&(hunk, line)).into_iter().flatten() {
            draw(doc, thread, None, reader);
        }
    }
}

/// In one row, for those that would only be in the way.
fn count_of(doc: &mut Doc, threads: &[&Thread], what: &str) {
    let Some(first) = threads.first() else {
        return;
    };
    let from = doc.rows.len();
    let comments = count(threads.len(), "comment is", "comments are");
    let indent = Span::raw(" ".repeat(INDENT));
    doc.wrapped(indent, &format!("{comments} {what}"), doc.theme.dim());
    leads_to(doc, from, first);
}

fn line_of(thread: &Thread) -> Option<u32> {
    thread.place.as_ref()?.line
}

/// The line that the thread is about, if it reads the same as when somebody wrote about it.
/// The comments and the changes can be from two different commits.
fn place_in(file: &FileChange, thread: &Thread, is_new: bool) -> Option<(usize, usize)> {
    let ChangeBody::Rows(hunks) = &file.body else {
        return None;
    };
    let line = line_of(thread)?;
    // GitHub sends the change up to the line that the comment is about.
    let last = thread.lines.last()?;
    let is_before = last.kind == RowKind::Removed;
    if is_before && is_new {
        return None;
    }
    let is_meant = |row: &Row| {
        let number = if is_before { row.old } else { row.new };
        let is_same_side = is_before == (row.kind == RowKind::Removed);
        is_same_side && number == Some(line) && row.text == last.text
    };
    hunks.iter().enumerate().find_map(|(at, hunk)| {
        let line = hunk.lines.iter().position(is_meant)?;
        Some((at, line))
    })
}

fn draw(doc: &mut Doc, thread: &Thread, place: Option<&str>, reader: Reader) {
    let from = doc.rows.len();
    if let Some(place) = place {
        doc.note(&format!("{}{place}:", " ".repeat(INDENT)));
    }
    if is_settled(thread) {
        draw_settled(doc, thread, reader);
    } else {
        draw_open(doc, thread, reader);
    }
    leads_to(doc, from, thread);
}

/// Nobody waits for it any more, so one row is enough.
fn draw_settled(doc: &mut Doc, thread: &Thread, reader: Reader) {
    let Some(first) = thread.remarks.first() else {
        return;
    };
    let state = if thread.is_resolved {
        "resolved"
    } else {
        "answered"
    };
    let mut lines = first.to_judge().lines().map(clean);
    let line = lines.find(|line| !line.trim().is_empty());
    let text = line.unwrap_or_else(|| NO_TEXT.into());
    let (who, when) = (who(first, reader.me), age(reader.now, first.at));
    let sign = doc.theme.sign(Tone::Quiet);
    let lead = vec![
        Span::styled(format!("{}{} ", " ".repeat(INDENT), signs::DONE), sign),
        doc.edge(BAR),
    ];
    let text = format!("{who}, {when}: {}", text.trim());
    let used = Line::from(lead.clone()).width() + width(&text) + state.len();
    let gap = doc.width.saturating_sub(used).max(GAP.len());
    let state = doc.dim(" ".repeat(gap) + state);
    doc.line_with(lead, Long::text(doc.dim(text)), vec![state]);
}

fn draw_open(doc: &mut Doc, thread: &Thread, reader: Reader) {
    let remarks = &thread.remarks;
    let left_out = remarks.len().saturating_sub(1 + LAST_REMARKS);
    for (index, remark) in remarks.iter().enumerate() {
        if index == 1 && left_out > 0 {
            let more = count(left_out, "more comment", "more comments");
            doc.note(&format!("{}{more} in the Review tab", " ".repeat(INDENT)));
        }
        if index == 0 || index > left_out {
            draw_remark(doc, remark, reader);
        }
    }
}

fn draw_remark(doc: &mut Doc, remark: &Remark, reader: Reader) {
    let who = Span::styled(who(remark, reader.me), doc.theme.title());
    let when = doc.dim(format!("{GAP}{}", age(reader.now, remark.at)));
    doc.line(vec![Span::raw(" ".repeat(INDENT)), who, when]);
    let from = doc.rows.len();
    doc.quoted(INDENT, remark.to_judge());
    let is_empty = doc.rows.len() == from;
    if is_empty {
        doc.note(&format!("{}{NO_TEXT}", " ".repeat(INDENT)));
    }
    let is_long = doc.rows.len() > from + MOST_ROWS;
    if is_long {
        doc.rows.truncate(from + MOST_ROWS);
    }
    if is_long || remark.is_cut {
        let indent = Span::raw(" ".repeat(INDENT));
        doc.wrapped(indent, GOES_ON, doc.theme.dim());
    }
}

/// `Enter` on these rows goes to the conversation.
fn leads_to(doc: &mut Doc, from: usize, thread: &Thread) {
    for row in &mut doc.rows[from..] {
        row.said = Some(thread.id.clone());
    }
}
