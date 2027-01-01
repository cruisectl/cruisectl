//! The rows of the list, and what is said about each of them.

use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::super::View;
use super::super::list::Entry;
use super::super::table::Group;
use super::super::words::{age, ago, count, repo_name};
use crate::domain::Subject;
use crate::domain::put_aside::{
    AsideEntry, AsideFiles, AsideKind, AsideList, OnlyAside, UnreadAside,
};
use crate::ui::hits::{AsideRow, Spot};
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, fit, width, wrap, wrapped};

pub(super) const GOING_BY: &str = "going by what was last loaded from GitHub";

pub(super) fn nothing_lost() -> String {
    format!("Nothing would be lost with it, {GOING_BY}.")
}
const LOOKING: &str = "Looking at what is nowhere else...";
/// Rows that the list leaves for what is nowhere else, so that it doesn't jump.
const ROOM_FOR_ONLY: usize = 3;

pub(super) struct Row {
    id: AsideRow,
    story: String,
    /// The branch, or the path of what nobody could read.
    name: String,
    repo: String,
    /// `None` if nobody could read it.
    entry: Option<AsideEntry>,
}

impl Entry for Row {
    type Id = AsideRow;

    fn id(&self) -> AsideRow {
        self.id.clone()
    }

    fn spot(&self) -> Spot {
        Spot::Aside(self.id())
    }

    fn texts(&self) -> Vec<&str> {
        vec![&self.story, &self.name, &self.repo]
    }

    /// The end of a path says which one it is.
    fn short_title(&self, columns: usize) -> Option<String> {
        if self.entry.is_some() {
            return None;
        }
        let mut starts = self.name.char_indices().map(|(at, _)| &self.name[at..]);
        let end = starts.find(|end| width(end) < columns)?;
        Some(format!("…{end}"))
    }
}

impl Row {
    pub fn cells(&self, view: &View) -> Vec<Span<'static>> {
        let dim = view.theme.dim();
        let entry = self.entry.as_ref();
        let calls = entry.is_none_or(|entry| may_go(entry, view.now));
        let kind = entry.map_or("", |entry| match entry.id.kind {
            AsideKind::WorkFolder => "work folder",
            AsideKind::AgentGit | AsideKind::LeftByAgent => "commits",
        });
        let stays = entry.map_or_else(String::new, |entry| how_long(entry, view));
        let since = entry.map_or_else(String::new, |entry| age(view.now, entry.since));
        vec![
            Span::styled(if calls { LOOK } else { "" }, view.theme.warning()),
            Span::raw(self.story.clone()),
            Span::raw(self.name.clone()),
            Span::raw(kind),
            Span::raw(stays),
            Span::styled(repo_name(&self.repo).to_owned(), dim),
            Span::styled(since, dim),
        ]
    }

    fn of(entry: &AsideEntry) -> Self {
        let story = entry.story.as_ref();
        Self {
            id: AsideRow::One(entry.id.clone()),
            story: story.map_or_else(String::new, |key| clean(&key.0)),
            name: clean(&entry.branch),
            repo: clean(&entry.id.repo),
            entry: Some(entry.clone()),
        }
    }

    /// Names that are no text can look the same, so `nth` says which one of this path it is.
    fn unread(one: &UnreadAside, nth: usize) -> Self {
        Self {
            id: AsideRow::Unread(one.path.clone(), nth),
            story: String::new(),
            name: clean(&one.path),
            repo: String::new(),
            entry: None,
        }
    }
}

/// Whether the next start of the engine can delete it with work in it.
fn may_go(entry: &AsideEntry, now: Timestamp) -> bool {
    let is_over = entry.stays_until.is_some_and(|until| until <= now);
    is_over && entry.id.kind == AsideKind::WorkFolder
}

fn how_long(entry: &AsideEntry, view: &View) -> String {
    match (entry.id.kind, entry.stays_until) {
        (_, None) => "stays".into(),
        (AsideKind::WorkFolder, Some(_)) if may_go(entry, view.now) => "may go soon".into(),
        (AsideKind::WorkFolder, Some(until)) => format!("until {}", day(until, view)),
        (AsideKind::AgentGit | AsideKind::LeftByAgent, Some(_)) => "while needed".into(),
    }
}

/// Without a year: it is never more than two weeks away.
fn day(at: Timestamp, view: &View) -> String {
    let day = view.time_zone.to_datetime(at).date();
    day.strftime("%-d %b").to_string()
}

/// What nobody could read, and then all the others, the newest first.
pub(super) fn groups(list: &AsideList) -> Vec<Group<Row>> {
    let unread = list.unread.iter().enumerate().map(|(at, one)| {
        let same = list.unread[..at].iter();
        let same = same.filter(|before| before.path == one.path);
        Row::unread(one, same.count())
    });
    let unread: Vec<Row> = unread.collect();
    let entries = list.entries.iter().map(Row::of).collect();
    let groups = [("Could not be read", unread), ("Put aside", entries)];
    let groups = groups.into_iter().filter(|(_, rows)| !rows.is_empty());
    let groups = groups.map(|(name, entries)| Group {
        name: name.into(),
        note: entries.len().to_string(),
        entries,
        empty: "",
    });
    groups.collect()
}

/// How many rows the texts need at most.
pub(super) fn height(list: &AsideList, view: &View, columns: usize) -> usize {
    let entries = list.entries.iter();
    let entries = entries.map(|entry| {
        let about = about(entry, view).into_iter().map(|(text, _)| text);
        let texts = about.chain([name(entry)]);
        texts.map(|text| wrap(&text, columns).len()).sum::<usize>() + ROOM_FOR_ONLY
    });
    let unread = list.unread.iter().map(|one| {
        let texts = [clean(&one.path), why_unread(one)];
        texts.map(|text| wrap(&text, columns).len()).iter().sum()
    });
    entries.chain(unread).max().unwrap_or(0)
}

/// All that is known about one of them, for below the list.
#[derive(Default)]
pub(super) struct AsideText {
    name: String,
    about: Vec<Line<'static>>,
    /// What is nowhere else, or why nobody knows.
    only: Vec<Line<'static>>,
    columns: usize,
}

impl AsideText {
    pub fn len(&self) -> usize {
        self.name_rows().len() + self.about.len() + self.only.len()
    }

    pub fn in_order(self) -> Vec<Line<'static>> {
        [self.name_rows(), self.about, self.only].concat()
    }

    /// For a window with only `room` rows for it: what is lost with it comes right after its
    /// name, which is whole or ends with `…`.
    pub fn most_important(self, room: usize) -> Vec<Line<'static>> {
        let mut name = self.name_rows();
        if name.len() + self.only.len() > room {
            name = vec![Line::styled(fit(&self.name, self.columns), name_style())];
        }
        let mut rows = [name, self.only, self.about].concat();
        rows.truncate(room);
        rows
    }

    fn name_rows(&self) -> Vec<Line<'static>> {
        wrapped(&self.name, self.columns, name_style())
    }
}

pub(super) fn name_style() -> Style {
    Style::new().bold()
}

pub(super) fn text(list: &AsideList, row: &AsideRow, view: &View, columns: usize) -> AsideText {
    let rows = |texts: Vec<(String, Style)>| -> Vec<Line<'static>> {
        let texts = texts.into_iter();
        texts
            .flat_map(|(text, style)| wrapped(&text, columns, style))
            .collect()
    };
    let text = match row {
        AsideRow::Unread(path, nth) => {
            let mut same = list.unread.iter().filter(|one| one.path == *path);
            same.nth(*nth).map(|one| AsideText {
                name: clean(&one.path),
                about: Vec::new(),
                only: wrapped(&why_unread(one), columns, Style::new()),
                columns,
            })
        }
        AsideRow::One(id) => {
            let entry = list.entries.iter().find(|entry| entry.id == *id);
            entry.map(|entry| AsideText {
                name: name(entry),
                about: rows(about(entry, view)),
                only: rows(what_is_there(entry, view)),
                columns,
            })
        }
    };
    text.unwrap_or_default()
}

fn why_unread(one: &UnreadAside) -> String {
    format!(
        "{} So nobody knows whether work is in it.",
        clean(&one.why).trim_end()
    )
}

pub fn name(entry: &AsideEntry) -> String {
    format!("{} in {}", clean(&entry.branch), clean(&entry.id.repo))
}

/// What stands below its name.
pub(super) fn about(entry: &AsideEntry, view: &View) -> Vec<(String, Style)> {
    let ago = ago(view.now, entry.since);
    let kind = match entry.id.kind {
        AsideKind::WorkFolder => format!("A whole work folder, put aside {ago}."),
        AsideKind::AgentGit => format!("What an agent has committed, put aside {ago}."),
        AsideKind::LeftByAgent => format!(
            "What an agent has committed. Its work folder is gone. The last change was {ago}."
        ),
    };
    vec![
        (kind, Style::new()),
        (stays(entry, view), Style::new()),
        (clean(&entry.path), view.theme.dim()),
    ]
}

fn stays(entry: &AsideEntry, view: &View) -> String {
    match (entry.id.kind, entry.stays_until) {
        (_, None) => "cruisectl never deletes it by itself.".into(),
        (AsideKind::WorkFolder, Some(_)) if may_go(entry, view.now) => {
            "cruisectl may delete it the next time that the engine starts, unless something in \
             it was changed since it was put aside."
                .into()
        }
        (AsideKind::WorkFolder, Some(until)) => format!(
            "It stays until {} at least. After that, cruisectl deletes it when the engine starts, \
             unless something in it was changed since it was put aside.",
            day(until, view)
        ),
        (AsideKind::AgentGit | AsideKind::LeftByAgent, Some(_)) => {
            "It stays while it has work that is nowhere else.".into()
        }
    }
}

/// The last answer about it, and why there is none or only an old one.
fn what_is_there(entry: &AsideEntry, view: &View) -> Vec<(String, Style)> {
    let at = Subject::OnlyAside(entry.id.clone());
    let only = view.looks.only_aside(&entry.id);
    let state = match (only, view.looks.has_failed(std::slice::from_ref(&at))) {
        (None, false) => Some((LOOKING.into(), view.theme.dim())),
        _ => view.looks.state(&at, view.now, view.theme),
    };
    let only = only.map(|only| (only_there(only), Style::new()));
    state.into_iter().chain(only).collect()
}

/// What a work folder can have that is nowhere else: one of it, and several.
pub(super) const COMMITS: (&str, &str) = ("commit", "commits");
pub(super) const OF_THE_AGENT: (&str, &str) = ("commit of the agent", "commits of the agent");
pub(super) const STAGED: (&str, &str) = ("staged file", "staged files");
pub(super) const CHANGED: (&str, &str) = ("changed file", "changed files");
pub(super) const NEW: (&str, &str) = ("new file or folder", "new files or folders");
pub(super) const IGNORED: (&str, &str) = ("ignored file or folder", "ignored files or folders");

/// In sentences. What nobody looked into is never left out.
fn only_there(only: &OnlyAside) -> String {
    let files = only.files.as_ref();
    let files = |of: fn(&AsideFiles) -> usize| files.map_or(0, of);
    let counts = [
        (only.own.total, COMMITS),
        (only.agent.total, OF_THE_AGENT),
        (only.staged.total, STAGED),
        (files(|x| x.changed.total), CHANGED),
        (files(|x| x.new.total), NEW),
        (files(|x| x.ignored.total), IGNORED),
    ];
    let counts = counts.into_iter().filter(|(number, _)| *number > 0);
    let counts: Vec<_> = counts
        .map(|(number, (one, many))| count(number, one, many))
        .collect();
    // First, so that it is the last to go if the window is small.
    let mut texts = nobody_looked(only);
    if !counts.is_empty() {
        texts.push(format!("Nowhere else, {GOING_BY}: {}.", counts.join(", ")));
    } else if only.is_empty() {
        texts.push(nothing_lost());
    }
    texts.join(" ")
}

/// What nobody looked into, in sentences.
pub(super) fn nobody_looked(only: &OnlyAside) -> Vec<String> {
    const NOT_COUNTED: &str = "its changed, new and ignored files aren't counted";
    let mut texts = Vec::new();
    let repos = count(only.repos.total, "other repo", "other repos");
    match (only.repos.total, &only.files) {
        (0, _) => {}
        (_, Some(_)) => texts.push(format!("Nobody looked into {repos} in it.")),
        (_, None) => texts.push(format!(
            "Nobody looked into {repos} in it, so {NOT_COUNTED}."
        )),
    }
    let folders = match only.too_deep.total {
        1 => "1 folder that is very deep in it".into(),
        many => format!("{many} folders that are very deep in it"),
    };
    match (only.too_deep.total, only.repos.total, &only.files) {
        (0, 0, None) => texts.push(format!("Nobody looked at its files, so {NOT_COUNTED}.")),
        (0, ..) => {}
        (_, 0, None) => texts.push(format!("Nobody looked into {folders}, so {NOT_COUNTED}.")),
        _ => texts.push(format!("Nobody looked into {folders}.")),
    }
    texts
}
