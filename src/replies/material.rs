//! What an AI gets of the comments, and what it doesn't get.

use std::path::Path;

use serde_json::{Value, json};

use super::{ReplyGap, ThreadGap, ToAnswer};
use crate::ai::{length, start};
use crate::clean::{clean, clean_draft};
use crate::domain::pr_text::{code_without_secrets, without_secrets};
use crate::domain::{Person, Remark, Row, RowKind, Thread};
use crate::git::{begins_key, is_private};

/// In characters, as they are sent: some signs take several there. GitHub takes no title
/// that is half as long.
const TITLE: usize = 500;
const TEXT: usize = 10_000;
const REMARK: usize = 4_000;
/// For all remarks of one thread.
const REMARKS: usize = 20_000;
/// For the lines of one thread.
const LINES: usize = 4_000;
/// For all threads together.
const ALL: usize = 100_000;
/// So many of them. An answer to more would be too long.
pub(super) const THREADS: usize = 40;
/// What stands around each of them in JSON.
const AROUND_LINE: usize = 3;
const AROUND_REMARK: usize = 50;
const AROUND_THREAD: usize = 250;
const CUT: &str = "\n[cut here]";

/// It is the same each time for the same pull request, so an answer can be compared with
/// what was asked.
pub(super) struct Material<'a> {
    title: String,
    text: String,
    /// Those that the AI gets. Their numbers begin at 1.
    pub threads: Vec<Shown<'a>>,
    pub gaps: Vec<ReplyGap>,
}

pub(super) struct Shown<'a> {
    pub thread: &'a Thread,
    path: Option<String>,
    lines: Vec<String>,
    remarks: Vec<ShownRemark>,
    gaps: Vec<ThreadGap>,
}

struct ShownRemark {
    who: String,
    waits: bool,
    text: String,
}

impl<'a> Material<'a> {
    pub fn new(about: &ToAnswer<'a>) -> Self {
        let mut gaps = Vec::new();
        let (title, is_title_cut) = cut(&without_secrets(&clean(about.title)), TITLE);
        let (text, is_text_cut) = cut(&without_secrets(&clean_draft(about.text)), TEXT);
        gaps.extend(is_title_cut.then_some(ReplyGap::Title));
        gaps.extend(is_text_cut.then_some(ReplyGap::Text));
        gaps.extend(about.talk.is_cut.then_some(ReplyGap::MoreComments));
        let people = People::new(about);
        let mut threads = Vec::new();
        let mut room = ALL;
        for thread in &about.talk.threads {
            if !thread.remarks.iter().any(|one| people.is_waiting(one)) {
                continue;
            }
            let gap = |gap| ReplyGap::Thread(thread.id.clone(), gap);
            // They are the newest ones, and may have settled everything.
            if thread.unread > 0 {
                gaps.push(gap(ThreadGap::NewestUnread));
                continue;
            }
            let shown = Shown::new(thread, &people);
            let rest = room.checked_sub(shown.length());
            let Some(rest) = rest.filter(|_| threads.len() < THREADS) else {
                gaps.push(gap(ThreadGap::NoRoom));
                continue;
            };
            room = rest;
            gaps.extend(shown.gaps.iter().copied().map(gap));
            threads.push(shown);
        }
        Self {
            title,
            text,
            threads,
            gaps,
        }
    }

    pub fn data(&self) -> Value {
        let threads = self.threads.iter().zip(1..);
        let threads: Vec<_> = threads.map(|(shown, n)| shown.data(n)).collect();
        json!({
            "title": self.title,
            "text": self.text,
            "threads": threads,
            "left_out": self.left_out(),
        })
    }

    /// What is missing in a thread stands there.
    fn left_out(&self) -> Vec<String> {
        let mut words = Vec::new();
        let mut threads = 0;
        for gap in &self.gaps {
            match gap {
                ReplyGap::Title => words.push("the end of the title".into()),
                ReplyGap::Text => words.push("the end of the text of the pull request".into()),
                ReplyGap::MoreComments => words.push("some comments".into()),
                ReplyGap::Thread(_, ThreadGap::NewestUnread | ThreadGap::NoRoom) => threads += 1,
                ReplyGap::Thread(..) => {}
            }
        }
        match threads {
            0 => {}
            1 => words.push("1 thread with comments".into()),
            many => words.push(format!("{many} threads with comments")),
        }
        words
    }
}

impl<'a> Shown<'a> {
    fn new(thread: &'a Thread, people: &People) -> Self {
        let path = thread.place.as_ref().map(|place| place.path.as_str());
        let is_private = are_private(path.unwrap_or_default(), &thread.lines);
        let (lines, are_lines_missing) = if is_private {
            (Vec::new(), false)
        } else {
            lines(&thread.lines)
        };
        let texts = thread.remarks.iter().map(|one| {
            let text = without_secrets(&clean_draft(&one.text));
            if one.is_cut {
                (cut_off(&text, REMARK), true)
            } else {
                cut(&text, REMARK)
            }
        });
        let texts: Vec<_> = texts.collect();
        let lengths: Vec<_> = texts.iter().map(|(text, _)| length(text)).collect();
        let newest = newest(&lengths);
        let mut is_any_cut = false;
        let mut remarks = Vec::new();
        for (at, (one, (text, is_cut))) in thread.remarks.iter().zip(texts).enumerate() {
            if at > 0 && at < newest {
                continue;
            }
            is_any_cut |= is_cut;
            remarks.push(ShownRemark {
                who: people.name(one),
                waits: people.is_waiting(one),
                text,
            });
        }
        let gaps = [
            (ThreadGap::OlderRemarks, newest > 1),
            (ThreadGap::LongRemark, is_any_cut),
            (ThreadGap::Lines, are_lines_missing),
            (ThreadGap::PrivateLines, is_private),
        ];
        let gaps = gaps.into_iter().filter(|(_, is_there)| *is_there);
        Self {
            thread,
            path: path.map(|path| code_without_secrets(&clean(path))),
            lines,
            remarks,
            gaps: gaps.map(|(gap, _)| gap).collect(),
        }
    }

    fn length(&self) -> usize {
        let remarks = self.remarks.iter();
        let remarks = remarks.map(|one| length(&one.text) + AROUND_REMARK);
        let lines = self.lines.iter().map(|line| length(line) + AROUND_LINE);
        let path = self.path.as_deref().map_or(0, length);
        remarks.chain(lines).sum::<usize>() + path + AROUND_THREAD
    }

    fn data(&self, number: usize) -> Value {
        let remarks = self
            .remarks
            .iter()
            .map(|one| json!({"who": one.who, "waits": one.waits, "text": one.text}));
        let left_out = self.gaps.iter().map(|gap| match gap {
            ThreadGap::NewestUnread => "the newest remarks",
            ThreadGap::NoRoom => "everything",
            ThreadGap::OlderRemarks => "remarks after the first one",
            ThreadGap::LongRemark => "the end of a remark",
            ThreadGap::Lines => "some of the lines",
            ThreadGap::PrivateLines => "the lines, which look like a key or a login",
        });
        let about = self.thread.about.map(|(first, last)| {
            if first == last {
                first.to_string()
            } else {
                format!("{first} to {last}")
            }
        });
        json!({
            "number": number.to_string(),
            "path": self.path,
            "about": about,
            "lines": self.lines,
            "lines_have_changed": self.thread.is_outdated,
            "remarks": remarks.collect::<Vec<_>>(),
            "left_out": left_out.collect::<Vec<_>>(),
        })
    }
}

/// Who is who, without their names.
struct People<'a> {
    author: &'a Person,
    /// In the order in which they first said something.
    reviewers: Vec<&'a str>,
}

impl<'a> People<'a> {
    fn new(about: &ToAnswer<'a>) -> Self {
        let mut people = Self {
            author: about.author,
            reviewers: Vec::new(),
        };
        for one in about.talk.threads.iter().flat_map(|thread| &thread.remarks) {
            if people.is_colleague(one) && !people.reviewers.contains(&&*one.author.id) {
                people.reviewers.push(&one.author.id);
            }
        }
        people
    }

    fn is_colleague(&self, remark: &Remark) -> bool {
        !remark.from_ai && !remark.is_bot && remark.author.id != self.author.id
    }

    fn is_waiting(&self, remark: &Remark) -> bool {
        remark.open && self.is_colleague(remark) && remark.has_words()
    }

    fn name(&self, remark: &Remark) -> String {
        let place = self
            .reviewers
            .iter()
            .position(|id| **id == remark.author.id);
        match place {
            _ if remark.from_ai => "an AI".into(),
            _ if remark.is_bot => "a bot".into(),
            Some(place) => format!("reviewer {}", place + 1),
            None => "you".into(),
        }
    }
}

/// From where on the remarks have room beside the first one. It is 1 if all have.
fn newest(lengths: &[usize]) -> usize {
    let Some((first, others)) = lengths.split_first() else {
        return 1;
    };
    let mut room = REMARKS.saturating_sub(*first);
    let mut from = lengths.len();
    for length in others.iter().rev() {
        let Some(rest) = room.checked_sub(*length) else {
            break;
        };
        room = rest;
        from -= 1;
    }
    from
}

/// By the name of the file, and by what is in the lines.
fn are_private(path: &str, rows: &[Row]) -> bool {
    let texts: Vec<_> = rows.iter().map(|row| row.text.as_str()).collect();
    texts.iter().any(|text| begins_key(text))
        || is_private(Path::new(path), texts.join("\n").as_bytes())
}

/// The last lines, since the comment stands below them, and whether anything is missing.
fn lines(rows: &[Row]) -> (Vec<String>, bool) {
    let mut room = LINES;
    let mut is_missing = false;
    let mut lines = Vec::new();
    for row in rows.iter().rev() {
        let (sign, number) = match row.kind {
            RowKind::Same => (' ', row.new),
            RowKind::Added => ('+', row.new),
            RowKind::Removed => ('-', row.old),
            RowKind::NoNewline => continue,
            RowKind::Cut => {
                is_missing = true;
                continue;
            }
        };
        let (code, is_cut) = row.code();
        is_missing |= is_cut;
        let gone = if sign == '-' { "-" } else { "" };
        let number = number.map(|number| format!("{gone}{number} "));
        let line = format!(
            "{}{sign}{}",
            number.unwrap_or_default(),
            code_without_secrets(code)
        );
        let Some(rest) = room.checked_sub(length(&line) + AROUND_LINE) else {
            is_missing = true;
            break;
        };
        room = rest;
        lines.push(line);
    }
    lines.reverse();
    (lines, is_missing)
}

/// The text, or its start with a mark if it is longer than `most` characters, and whether
/// it is.
fn cut(text: &str, most: usize) -> (String, bool) {
    if start(text, most).is_none() {
        return (text.into(), false);
    }
    (cut_off(text, most), true)
}

/// With the mark in any case.
fn cut_off(text: &str, most: usize) -> String {
    let start = start(text, most.saturating_sub(length(CUT)));
    format!("{}{CUT}", start.unwrap_or(text))
}
