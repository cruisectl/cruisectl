//! The rows for repos, for what an AI suggests in one, and for what is missing there.

use jiff::Timestamp;
use ratatui::text::Span;

use crate::domain::Subject;
use crate::domain::review::Said;
use crate::domain::rule::{
    CommentSource, GuideEntry, KeptComment, RuleGaps, RuleSuggestion, RuleWay, RulesPage,
    WhyRuleDropped,
};
use crate::ui::hits::{RuleRow, Spot};
use crate::ui::screens::list::Entry;
use crate::ui::screens::looks::Looks;
use crate::ui::screens::table::Group;
use crate::ui::screens::words::{LOADING, age, count};
use crate::ui::signs::{ASKS, DONE, FOLDED, LOOK, OPEN, UNSURE, WAITS};
use crate::ui::text::clean;
use crate::ui::theme::{Theme, Tone};

const NOBODY_ASKED: &str = "None yet. An AI finds what reviewers say again and again, if you ask \
                            it.";
const ALL_DECIDED: &str = "Nothing to decide.";
const UNREAD: &str = "They can't be read.";

/// A repo in the list.
pub struct Repo {
    name: String,
    sign: &'static str,
    words: String,
    tone: Tone,
    /// What else is worth a look, or why nothing is known.
    note: String,
    /// When an AI looked last.
    at: Option<Timestamp>,
}

impl Repo {
    /// Only to find it again.
    pub fn named(name: &str) -> Self {
        Self {
            name: name.into(),
            sign: "",
            words: String::new(),
            tone: Tone::Quiet,
            note: String::new(),
            at: None,
        }
    }

    pub fn of(name: &str, looks: &Looks) -> Self {
        let problem = looks.problem(&Subject::Rules(name.into()));
        let (sign, words, tone, note) = match (looks.rules(name), problem) {
            // An old page doesn't say how it is now.
            (_, Some(why)) => {
                let (sign, words, tone) = not_read();
                (sign, words, tone, clean(why))
            }
            (None, None) => (WAITS, LOADING.into(), Tone::Quiet, String::new()),
            (Some(page), None) => {
                let (sign, words, tone) = standing(page);
                (sign, words, tone, note_of(page))
            }
        };
        let page = looks.rules(name).filter(|_| problem.is_none());
        let answer = page.and_then(|page| page.rules.answer.as_ref());
        Self {
            name: name.into(),
            sign,
            words,
            tone,
            note,
            at: answer.map(|answer| answer.at),
        }
    }

    pub fn cells(&self, now: Timestamp, theme: Theme) -> Vec<Span<'static>> {
        let since = self.at.map_or_else(String::new, |at| age(now, at));
        vec![
            Span::styled(self.sign, theme.sign(self.tone)),
            Span::raw(clean(&self.name)),
            Span::styled(self.words.clone(), theme.word(self.tone)),
            Span::styled(self.note.clone(), theme.word(Tone::Quiet)),
            Span::styled(since, theme.dim()),
        ]
    }
}

impl Entry for Repo {
    type Id = String;

    fn id(&self) -> String {
        self.name.clone()
    }

    fn spot(&self) -> Spot {
        Spot::RulesOf(self.name.clone())
    }

    fn texts(&self) -> Vec<&str> {
        vec![&self.name]
    }
}

fn standing(page: &RulesPage) -> (&'static str, String, Tone) {
    if page.unread.is_some() {
        return not_read();
    }
    let open = page.rules.open().count();
    if open > 0 {
        let words = count(open, "suggestion", "suggestions");
        return (ASKS, words, Tone::Ask);
    }
    match page.rules.answer {
        Some(_) => (DONE, "Nothing to decide".into(), Tone::Quiet),
        // One can have looked and failed.
        None => (WAITS, "No rules yet".into(), Tone::Quiet),
    }
}

fn not_read() -> (&'static str, String, Tone) {
    (UNSURE, "Not read".into(), Tone::Ask)
}

fn note_of(page: &RulesPage) -> String {
    if let Some(why) = &page.unread {
        return clean(why);
    }
    if !page.problems.is_empty() {
        return "Not all could be read".into();
    }
    if page.hindered.is_some() {
        return "Nothing came of the last look".into();
    }
    match page.new_comments {
        0 => String::new(),
        new => count(new, "new comment", "new comments"),
    }
}

/// On the page of one repo.
pub struct Row {
    id: RuleRow,
    sign: &'static str,
    tone: Tone,
    kind: String,
    title: String,
    right: String,
    /// When that was, instead of `right`.
    at: Option<Timestamp>,
    /// What the filter looks through.
    words: Vec<String>,
}

impl Entry for Row {
    type Id = RuleRow;

    fn id(&self) -> RuleRow {
        self.id.clone()
    }

    fn spot(&self) -> Spot {
        Spot::Rule(self.id.clone())
    }

    fn texts(&self) -> Vec<&str> {
        let own = [&self.kind, &self.title].into_iter();
        own.chain(&self.words).map(String::as_str).collect()
    }
}

impl Row {
    pub fn cells(&self, now: Timestamp, theme: Theme) -> Vec<Span<'static>> {
        let right = self.at.map(|at| age(now, at));
        vec![
            Span::styled(self.sign, theme.sign(self.tone)),
            Span::raw(self.kind.clone()),
            Span::raw(self.title.clone()),
            Span::styled(right.unwrap_or_else(|| self.right.clone()), theme.dim()),
        ]
    }

    fn of(id: RuleRow, it: &RuleSuggestion, is_open: bool) -> Self {
        let (kind, title, right) = match it {
            RuleSuggestion::Rule(rule) => {
                let number = rule.comments.len();
                let kind = match rule.way {
                    RuleWay::Linter => "Linter",
                    RuleWay::Test => "Test",
                    RuleWay::Sentence { .. } => "Sentence",
                };
                let right = count(number, "comment", "comments");
                (kind, clean(rule.words.as_str()), right)
            }
            RuleSuggestion::Removal(it) => {
                let right = format!("line {}", it.entry.first);
                ("Remove", first_line(&it.entry), right)
            }
        };
        Self {
            id,
            sign: if is_open { OPEN } else { FOLDED },
            tone: Tone::Quiet,
            kind: kind.into(),
            title,
            right,
            at: None,
            words: Vec::new(),
        }
    }

    fn behind(id: RuleRow, kind: &str, title: String) -> Self {
        Self {
            id,
            sign: "",
            tone: Tone::Quiet,
            kind: format!("  {kind}"),
            title,
            right: String::new(),
            at: None,
            words: Vec::new(),
        }
    }
}

fn first_line(entry: &GuideEntry) -> String {
    let lines = entry.lines.iter().map(|line| clean(line));
    let mut lines = lines.map(|line| line.trim().to_owned());
    lines.find(|line| !line.is_empty()).unwrap_or_default()
}

/// Whether `Enter` shows more of this one.
pub fn has_more(row: &RuleRow) -> bool {
    matches!(row, RuleRow::Suggested(_) | RuleRow::Declined(_))
}

/// What that is, for the last line.
pub fn name_of_more(row: &RuleRow) -> &'static str {
    match suggestion(row) {
        Some(RuleSuggestion::Removal(_)) => "Show lines",
        _ => "Show comments",
    }
}

/// The suggestion that the row is or belongs to.
pub fn suggestion(row: &RuleRow) -> Option<&RuleSuggestion> {
    match row {
        RuleRow::Suggested(it) | RuleRow::Declined(it) => Some(it),
        RuleRow::Behind(of, _) | RuleRow::Why(of) => suggestion(of),
        RuleRow::LastLook | RuleRow::Missing(_) => None,
    }
}

/// The comment that the row is about.
pub fn source(row: &RuleRow) -> Option<&CommentSource> {
    match (row, suggestion(row)?) {
        (RuleRow::Behind(_, nth), RuleSuggestion::Rule(rule)) => rule.comments.get(*nth),
        _ => None,
    }
}

/// What the AI says why. A linter or a test needs no reason.
pub fn reason(of: &RuleSuggestion) -> Option<&Said> {
    match of {
        RuleSuggestion::Rule(rule) => match &rule.way {
            RuleWay::Sentence { why } => Some(why),
            RuleWay::Linter | RuleWay::Test => None,
        },
        RuleSuggestion::Removal(it) => Some(&it.why),
    }
}

/// The part of the guide that the row is about.
pub fn entry(row: &RuleRow) -> Option<&GuideEntry> {
    match (row, suggestion(row)?) {
        (RuleRow::Behind(_, 1), RuleSuggestion::Removal(it)) => it.same_as.as_ref(),
        (_, RuleSuggestion::Removal(it)) => Some(&it.entry),
        _ => None,
    }
}

pub fn comment<'a>(page: &'a RulesPage, from: &CommentSource) -> Option<&'a KeptComment> {
    page.comments.iter().find(|kept| kept.from == *from)
}

/// What `Copy` takes, and what to say about it.
pub fn copied(page: &RulesPage, row: &RuleRow) -> Option<(String, &'static str)> {
    if let RuleRow::Why(of) = row {
        let why = reason(suggestion(of)?)?;
        return Some((clean_lines(why.as_str()), "Copied the reason."));
    }
    if let Some(entry) = entry(row) {
        let lines: Vec<String> = entry.lines.iter().map(|line| clean(line)).collect();
        return Some((lines.join("\n"), "Copied these lines of the guide."));
    }
    if let Some(from) = source(row) {
        let words = &comment(page, from)?.words;
        return Some((clean_lines(words.as_str()), "Copied the comment."));
    }
    let RuleSuggestion::Rule(rule) = suggestion(row)? else {
        return None;
    };
    Some((
        clean_lines(rule.words.as_str()),
        "Copied the rule. Add it to the repo yourself.",
    ))
}

fn clean_lines(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(clean).collect();
    lines.join("\n")
}

/// What the user can decide about, then what they have declined, and what isn't here.
pub fn groups(page: &RulesPage, unfolded: &[RuleRow]) -> Vec<Group<Row>> {
    let rows = |id: RuleRow| {
        let is_open = unfolded.contains(&id);
        let first = suggestion(&id).map(|it| Row::of(id.clone(), it, is_open));
        let behind = if is_open {
            behind(page, &id)
        } else {
            Vec::new()
        };
        first.into_iter().chain(behind)
    };
    let open = page.rules.open().cloned();
    let open = open.map(|it| RuleRow::Suggested(Box::new(it)));
    let mut all = vec![Group {
        name: "Suggestions".into(),
        note: String::new(),
        entries: open.flat_map(rows).collect(),
        empty: match page.rules.answer {
            _ if page.unread.is_some() => UNREAD,
            Some(_) => ALL_DECIDED,
            None => NOBODY_ASKED,
        },
    }];
    // The newest one is what somebody looks for who declined it by accident.
    let declined = page.rules.declined.iter().rev().cloned();
    let declined = declined.map(|it| RuleRow::Declined(Box::new(it)));
    let note = |id, title| Row {
        id,
        sign: LOOK,
        tone: Tone::Ask,
        kind: String::new(),
        title,
        right: String::new(),
        at: None,
        words: Vec::new(),
    };
    let last_look = last_look(page).map(|why| format!("It came to nothing: {why}"));
    let last_look = last_look.map(|text| note(RuleRow::LastLook, text));
    let missing = missing(page).into_iter().enumerate();
    let missing = missing.map(|(nth, text)| note(RuleRow::Missing(nth), text));
    let others = [
        ("Declined", declined.flat_map(rows).collect::<Vec<_>>()),
        ("Last look by itself", last_look.into_iter().collect()),
        ("Not complete", missing.collect()),
    ];
    for (name, entries) in others {
        if !entries.is_empty() {
            all.push(Group {
                name: name.into(),
                note: String::new(),
                entries,
                empty: "",
            });
        }
    }
    all
}

/// The reason has a row of its own, since a small window can't show all at once.
fn behind(page: &RulesPage, of: &RuleRow) -> Vec<Row> {
    let why = suggestion(of).and_then(reason).map(|why| {
        let id = RuleRow::Why(Box::new(of.clone()));
        Row::behind(id, "Why", clean(why.as_str()))
    });
    why.into_iter().chain(sources(page, of)).collect()
}

/// The comments that a rule comes from, or the lines that a removal is about.
fn sources(page: &RulesPage, of: &RuleRow) -> Vec<Row> {
    let id = |nth| RuleRow::Behind(Box::new(of.clone()), nth);
    match suggestion(of) {
        Some(RuleSuggestion::Rule(rule)) => {
            let row = |(nth, from): (usize, &CommentSource)| {
                let kind = format!("#{}", from.pr.number);
                let Some(kept) = comment(page, from) else {
                    return Row::behind(id(nth), &kind, "This comment is gone.".into());
                };
                let words = clean(kept.words.as_str());
                let path = kept.place.iter().map(|place| place.path.clone());
                Row {
                    at: Some(kept.at),
                    words: path.collect(),
                    ..Row::behind(id(nth), &kind, words)
                }
            };
            rule.comments.iter().enumerate().map(row).collect()
        }
        Some(RuleSuggestion::Removal(it)) => {
            let both = [("Goes", Some(&it.entry)), ("Stays", it.same_as.as_ref())];
            let row = |(nth, (kind, entry)): (usize, (&str, Option<&GuideEntry>))| {
                let entry = entry?;
                Some(Row {
                    right: format!("line {}", entry.first),
                    ..Row::behind(id(nth), kind, first_line(entry))
                })
            };
            both.into_iter().enumerate().filter_map(row).collect()
        }
        None => Vec::new(),
    }
}

/// Whether something couldn't be read. That the AI left something out is no such thing.
pub fn lacks_something(page: &RulesPage) -> bool {
    let gaps = page.rules.answer.as_ref().map(|answer| &answer.gaps);
    let has_gap = gaps.is_some_and(|gaps| {
        let RuleGaps {
            files,
            older: _,
            unknown,
            unnamed,
            unread,
        } = gaps;
        !files.is_empty() || !unread.is_empty() || *unknown > 0 || *unnamed > 0
    });
    has_gap || page.unread.is_some() || page.unnamed > 0 || !page.problems.is_empty()
}

/// Why nothing came of the last look that nobody asked for. Nothing is missing here for that.
pub fn last_look(page: &RulesPage) -> Option<String> {
    let why = page.hindered.as_ref();
    // What can't be read stops each look, and stands there already.
    let why = why.filter(|why| page.unread.as_ref() != Some(why));
    why.map(|why| clean(why))
}

/// All that the user can't see here, or that the AI didn't get.
pub fn missing(page: &RulesPage) -> Vec<String> {
    let unread = page.unread.iter().chain(&page.problems);
    let mut all: Vec<String> = unread.map(|text| clean(text)).collect();
    if page.unnamed > 0 {
        let (whose, look) = if page.unnamed == 1 {
            (
                "comment doesn't",
                "its pull request names. Look at the pull request again while it's",
            )
        } else {
            (
                "comments don't",
                "their pull requests name. Look at the pull requests again while they're",
            )
        };
        all.push(format!(
            "{} {whose} count yet, since cruisectl doesn't know which issues {look} on your list.",
            page.unnamed
        ));
    }
    let Some(answer) = &page.rules.answer else {
        return all;
    };
    let gaps = &answer.gaps;
    // Some have a reason behind the name.
    all.extend(gaps.files.iter().map(|file| {
        let file = clean(file);
        format!("The AI didn't get all of {file}, so it can suggest what is in it.")
    }));
    if gaps.older > 0 {
        let older = count(gaps.older, "older comment", "older comments");
        all.push(format!(
            "The AI didn't get {older}. It gets only the newest ones."
        ));
    }
    if gaps.unknown > 0 {
        let unknown = count(gaps.unknown, "comment", "comments");
        let which = if gaps.unknown == 1 { "it" } else { "them" };
        all.push(format!(
            "The AI didn't get {unknown}, since cruisectl couldn't find out whether everybody \
             whose words are in {which} may change the repo."
        ));
    }
    // If as many still don't count, that says it already.
    if gaps.unnamed > page.unnamed {
        let unnamed = count(gaps.unnamed, "comment", "comments");
        let whose = if gaps.unnamed == 1 {
            "its pull request names"
        } else {
            "their pull requests name"
        };
        all.push(format!(
            "The AI didn't get {unnamed}, since cruisectl didn't know which issues {whose}. \
             cruisectl can know more by now, so ask the AI again if it should look at all."
        ));
    }
    let gone = gaps
        .unread
        .iter()
        .filter(|text| !page.problems.contains(text));
    all.extend(gone.map(|text| clean(text)));
    all.extend(left_out(answer.said.dropped.iter()));
    all
}

fn left_out<'a>(dropped: impl Iterator<Item = (&'a WhyRuleDropped, &'a usize)>) -> Option<String> {
    let dropped: Vec<_> = dropped.filter(|(_, number)| **number > 0).collect();
    let all: usize = dropped.iter().map(|(_, number)| **number).sum();
    let why = dropped.iter().map(|(why, number)| {
        let why = match why {
            WhyRuleDropped::MadeUp => "something in it isn't there",
            WhyRuleDropped::NoWholeEntry => "not exactly one entry to take out",
            WhyRuleDropped::TooFew => "too few comments or pull requests",
            WhyRuleDropped::InGuide => "already in the guide",
            WhyRuleDropped::Declined => "declined by you before",
            WhyRuleDropped::Twice => "the same as another one, or against it",
            WhyRuleDropped::Unclear => "unclear or too long",
            WhyRuleDropped::TooMany => "too many at once",
        };
        format!("{why} ({number})")
    });
    let why: Vec<String> = why.collect();
    let verb = if all == 1 { "was" } else { "were" };
    let all = (all > 0).then(|| count(all, "suggestion", "suggestions"))?;
    Some(format!(
        "{all} of the AI {verb} left out: {}.",
        why.join(", ")
    ))
}
