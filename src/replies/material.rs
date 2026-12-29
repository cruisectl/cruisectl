//! What an AI gets of the comments, and what it doesn't get.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

use super::{Asked, NoQuestion, ToAnswer};
use crate::ai::{length, start};
use crate::clean::{clean, clean_draft};
use crate::domain::pr_text::{all_code_without_secrets, all_without_secrets, code_without_secrets};
use crate::domain::replies::{AskedThread, ReplyGap, ThreadGap};
use crate::domain::{Person, Remark, Row, RowKind, Thread, ThreadId, ThreadKind};
use crate::git::{have_key, is_private};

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
const AROUND_THREAD: usize = 400;
const CUT: &str = "\n[cut here]";

pub(super) struct Material<'a> {
    people: People<'a>,
    title: String,
    text: String,
    /// Those that the AI gets. Their numbers begin at 1.
    pub threads: Vec<Shown<'a>>,
    pub gaps: Vec<ReplyGap>,
    /// Whether somebody can wait in what we couldn't read.
    is_unread: bool,
}

/// What the material is for.
#[derive(Clone, Copy)]
enum For<'t> {
    /// Drafts for all threads.
    Drafts,
    /// The reply in one thread.
    Reply(&'t ThreadId),
    /// The files that change for one thread. The path of a home stays as it is, since with
    /// another one the files would be wrong.
    Files(&'t ThreadId),
}

pub(super) struct Shown<'a> {
    thread: &'a Thread,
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
        Self::of(about, For::Drafts)
    }

    /// The same with only this thread, if somebody waits in it.
    pub fn of_thread(about: &ToAnswer<'a>, id: &ThreadId) -> Self {
        Self::of(about, For::Reply(id))
    }

    /// The same for whoever changes the files.
    pub fn for_files(about: &ToAnswer<'a>, id: &ThreadId) -> Self {
        Self::of(about, For::Files(id))
    }

    fn of(about: &ToAnswer<'a>, what: For) -> Self {
        let only = match what {
            For::Drafts => None,
            For::Reply(id) | For::Files(id) => Some(id),
        };
        let is_meant = |thread: &Thread| only.is_none_or(|id| thread.id == *id);
        let mut gaps = Vec::new();
        let people = People::new(about, matches!(what, For::Files(_)));
        let (title, is_title_cut) = people.safe_start(clean(about.title), TITLE);
        let (text, is_text_cut) = people.safe_start(clean_draft(about.text), TEXT);
        gaps.extend(is_title_cut.then_some(ReplyGap::Title));
        gaps.extend(is_text_cut.then_some(ReplyGap::Text));
        gaps.extend(about.talk.is_cut.then_some(ReplyGap::MoreComments));
        let is_other_below = |thread: &Thread| {
            let has_words = thread.remarks.iter().any(Remark::has_words);
            let is_sent = is_meant(thread) && people.is_waiting_in(thread);
            thread.kind != ThreadKind::Lines && has_words && !is_sent
        };
        let are_others_below = about.talk.threads.iter().any(is_other_below);
        let mut threads = Vec::new();
        let mut room = ALL;
        let is_there = only.is_some() && about.talk.threads.iter().any(is_meant);
        let mut is_unread = about.talk.is_cut && !is_there;
        for thread in about.talk.threads.iter().filter(|one| is_meant(one)) {
            let can_wait_unread = thread.unread > 0 && !thread.is_resolved;
            if !people.is_waiting_in(thread) && !can_wait_unread {
                continue;
            }
            let gap = |gap| ReplyGap::Thread(thread.id.clone(), gap);
            // They are the newest ones, and may have settled everything.
            if thread.unread > 0 {
                gaps.push(gap(ThreadGap::NewestUnread));
                is_unread = true;
                continue;
            }
            let mut shown = Shown::new(thread, &people);
            if are_others_below && thread.kind != ThreadKind::Lines {
                shown.gaps.push(ThreadGap::OtherComments);
            }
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
            people,
            title,
            text,
            threads,
            gaps,
            is_unread,
        }
    }

    /// Why there is nothing to ask, if it has no threads.
    pub fn no_question(&self) -> NoQuestion {
        if self.is_unread {
            NoQuestion::Unread
        } else {
            NoQuestion::NobodyWaits
        }
    }

    pub fn data(&self) -> Value {
        let threads = self.threads.iter().zip(1..);
        let threads = threads.map(|(shown, number)| {
            let mut data = shown.data();
            data["number"] = number.to_string().into();
            data
        });
        let threads: Vec<_> = threads.collect();
        json!({
            "title": self.title,
            "text": self.text,
            "threads": threads,
            "left_out": self.left_out(),
        })
    }

    /// The same for one of the threads, without what is left out.
    pub fn data_of(&self, shown: &Shown) -> Value {
        json!({"title": self.title, "text": self.text, "thread": shown.data()})
    }

    /// The start of another text about these comments, without secrets and names, and whether
    /// any of it is missing.
    pub fn safe_start(&self, text: String, most: usize) -> (String, bool) {
        self.people.safe_start(text, most)
    }

    pub fn asked(self) -> Asked {
        let threads = self.threads.iter();
        Asked {
            threads: threads.map(Shown::asked).collect(),
            gaps: self.gaps,
        }
    }

    /// What is missing in a thread stands there.
    pub fn left_out(&self) -> Vec<String> {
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
            let (sent, is_missing) = lines(&thread.lines);
            (sent, is_missing || !has_all_lines(thread))
        };
        let texts = thread.remarks.iter().map(|one| {
            let text = clean_draft(&one.text);
            if one.is_cut {
                (cut_off(&people.safe(text).0, REMARK), true)
            } else {
                people.safe_start(text, REMARK)
            }
        });
        let texts: Vec<_> = texts.collect();
        let waits = thread.remarks.iter().map(|one| people.is_waiting(one));
        let lengths = texts.iter().map(|(text, _)| length(text));
        let kept = kept(&lengths.zip(waits).collect::<Vec<_>>());
        let mut is_any_cut = false;
        let (mut is_waiting_gone, mut is_older_gone) = (false, false);
        let mut remarks = Vec::new();
        for (at, (one, (text, is_cut))) in thread.remarks.iter().zip(texts).enumerate() {
            let waits = people.is_waiting(one);
            if !kept[at] {
                is_waiting_gone |= waits;
                is_older_gone |= !waits;
                continue;
            }
            is_any_cut |= is_cut;
            remarks.push(ShownRemark {
                who: people.name(one),
                waits,
                text,
            });
        }
        let gaps = [
            (ThreadGap::WaitingRemarks, is_waiting_gone),
            (ThreadGap::OlderRemarks, is_older_gone),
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

    /// As it is now, to notice later that somebody has written since.
    pub fn asked(&self) -> AskedThread {
        AskedThread::new(self.thread)
    }

    fn data(&self) -> Value {
        let remarks = self
            .remarks
            .iter()
            .map(|one| json!({"who": one.who, "waits": one.waits, "text": one.text}));
        let left_out = self.gaps.iter().map(|gap| match gap {
            ThreadGap::NewestUnread => "the newest remarks",
            ThreadGap::NoRoom => "everything",
            ThreadGap::WaitingRemarks => "older remarks that wait",
            ThreadGap::OlderRemarks => "older remarks that don't wait",
            ThreadGap::OtherComments => "other comments below the pull request",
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
    reviewers: Vec<&'a Person>,
    /// Whether the path of a home stays in a text.
    keeps_homes: bool,
}

impl<'a> People<'a> {
    fn new(about: &ToAnswer<'a>, keeps_homes: bool) -> Self {
        let mut people = Self {
            author: about.author,
            reviewers: Vec::new(),
            keeps_homes,
        };
        for one in about.talk.threads.iter().flat_map(|thread| &thread.remarks) {
            let is_known = people
                .reviewers
                .iter()
                .any(|known| known.id == one.author.id);
            if people.is_colleague(one) && !is_known {
                people.reviewers.push(&one.author);
            }
        }
        people
    }

    fn is_colleague(&self, remark: &Remark) -> bool {
        !remark.from_ai && !remark.is_bot && remark.author.id != self.author.id
    }

    fn is_waiting(&self, remark: &Remark) -> bool {
        self.is_colleague(remark) && remark.waits_for_author()
    }

    fn is_waiting_in(&self, thread: &Thread) -> bool {
        thread.remarks.iter().any(|one| self.is_waiting(one))
    }

    /// The start of a text, without secrets and names, and whether any of it is missing.
    fn safe_start(&self, text: String, most: usize) -> (String, bool) {
        let (text, has_more) = self.safe(text);
        let (text, is_cut) = cut(&text, most);
        (text, is_cut || has_more)
    }

    /// The text without secrets and names, and whether other words were hidden with a secret.
    fn safe(&self, text: String) -> (String, bool) {
        let (texts, has_more) = if self.keeps_homes {
            all_code_without_secrets(&[text])
        } else {
            all_without_secrets(&[text])
        };
        (self.unnamed(&texts.concat()), has_more)
    }

    /// The text without the logins of these people after an `@`. Nobody can tell the names of
    /// others from words.
    fn unnamed(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('@') {
            out += before;
            let is_part = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
            let end = after.find(|c| !is_part(c)).unwrap_or(after.len());
            let login = after[..end].trim_end_matches(['-', '_']);
            let is_apart = !out.ends_with(|c: char| c.is_ascii_alphanumeric());
            match self.who_is(login).filter(|_| is_apart) {
                Some(who) => {
                    out.extend(["[", &who, "]"]);
                    rest = &after[login.len()..];
                }
                None => {
                    out.push('@');
                    rest = after;
                }
            }
        }
        out + rest
    }

    fn who_is(&self, login: &str) -> Option<String> {
        let is = |person: &Person| person.name.eq_ignore_ascii_case(login);
        if is(self.author) {
            return Some("you".into());
        }
        let place = self.reviewers.iter().position(|person| is(person))?;
        Some(format!("reviewer {}", place + 1))
    }

    fn name(&self, remark: &Remark) -> String {
        let place = self
            .reviewers
            .iter()
            .position(|known| known.id == remark.author.id);
        match place {
            _ if remark.from_ai => "an AI".into(),
            _ if remark.is_bot => "a bot".into(),
            Some(place) => format!("reviewer {}", place + 1),
            None => "you".into(),
        }
    }
}

/// Which remarks have room, from their lengths and whether they wait. First come those that
/// wait, then the first one of the thread, since the others are about it. Of the rest, the
/// newest count more.
fn kept(remarks: &[(usize, bool)]) -> Vec<bool> {
    let places = |is_wanted: bool| {
        let newest = remarks.iter().enumerate().rev();
        newest.filter(move |(_, (_, waits))| *waits == is_wanted)
    };
    let first = places(false).filter(|(at, _)| *at == 0);
    let mut kept = vec![false; remarks.len()];
    let mut room = REMARKS;
    for group in [
        places(true).collect::<Vec<_>>(),
        first.collect(),
        places(false).filter(|(at, _)| *at > 0).collect(),
    ] {
        for (at, (length, _)) in group {
            let Some(rest) = room.checked_sub(*length) else {
                break;
            };
            room = rest;
            kept[at] = true;
        }
    }
    kept
}

/// Whether all lines that the comment is about are there. One about lines has at least one.
fn has_all_lines(thread: &Thread) -> bool {
    let Some((first, last)) = thread.about else {
        return thread.kind != ThreadKind::Lines || !thread.lines.is_empty();
    };
    let numbers: BTreeSet<_> = thread.lines.iter().filter_map(|row| row.new).collect();
    let there = numbers.range(first..=last.max(first)).count();
    u64::try_from(there).ok() == Some(u64::from(last.max(first) - first) + 1)
}

/// By the name of the file, and by what is in the lines.
fn are_private(path: &str, rows: &[Row]) -> bool {
    let texts: Vec<_> = rows.iter().map(|row| row.text.as_str()).collect();
    have_key(texts.iter().copied()) || is_private(Path::new(path), texts.join("\n").as_bytes())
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
            code_without_secrets(&clean(&code.replace('\t', "    ")))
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
pub(super) fn cut(text: &str, most: usize) -> (String, bool) {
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
