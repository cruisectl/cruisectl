//! The rows of the list, and what is said about each of them.

use jiff::Timestamp;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::super::View;
use super::super::list::Entry;
use super::super::table::Group;
use super::super::words::{age, count, repo_name};
use crate::domain::Subject;
use crate::domain::put_aside::{
    AsideEntry, AsideFiles, AsideKind, AsideList, OnlyAside, UnreadAside,
};
use crate::ui::hits::{AsideRow, Spot};
use crate::ui::signs::LOOK;
use crate::ui::text::{clean, width, wrap};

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

    fn unread(one: &UnreadAside) -> Self {
        Self {
            id: AsideRow::Unread(one.path.clone()),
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
    let unread: Vec<Row> = list.unread.iter().map(Row::unread).collect();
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
    let entries = entries.map(|entry| about(entry, view, columns).len() + ROOM_FOR_ONLY);
    let unread = list.unread.iter();
    let unread = unread.map(|one| about_unread(one, columns).len());
    entries.chain(unread).max().unwrap_or(0)
}

/// All that is known about it, for below the list.
pub(super) fn text(
    list: &AsideList,
    row: &AsideRow,
    view: &View,
    columns: usize,
) -> Vec<Line<'static>> {
    match row {
        AsideRow::Unread(path) => {
            let one = list.unread.iter().find(|one| one.path == *path);
            one.map_or_else(Vec::new, |one| about_unread(one, columns))
        }
        AsideRow::One(id) => {
            let Some(entry) = list.entries.iter().find(|entry| entry.id == *id) else {
                return Vec::new();
            };
            let mut lines = about(entry, view, columns);
            for (text, style) in what_is_there(entry, view) {
                lines.extend(wrapped(&text, columns, style));
            }
            lines
        }
    }
}

fn wrapped(text: &str, columns: usize, style: Style) -> Vec<Line<'static>> {
    let rows = wrap(text, columns).into_iter();
    rows.map(|row| Line::styled(row, style)).collect()
}

fn about_unread(one: &UnreadAside, columns: usize) -> Vec<Line<'static>> {
    let why = format!(
        "{} So nobody knows whether work is in it.",
        clean(&one.why).trim_end()
    );
    let path = wrapped(&clean(&one.path), columns, Style::new().bold());
    [path, wrapped(&why, columns, Style::new())].concat()
}

fn about(entry: &AsideEntry, view: &View, columns: usize) -> Vec<Line<'static>> {
    let name = format!("{} in {}", clean(&entry.branch), clean(&entry.id.repo));
    let ago = match age(view.now, entry.since).as_str() {
        "now" => "just now".into(),
        age => format!("{age} ago"),
    };
    let kind = match entry.id.kind {
        AsideKind::WorkFolder => format!("A whole work folder, put aside {ago}."),
        AsideKind::AgentGit => format!("What an agent has committed, put aside {ago}."),
        AsideKind::LeftByAgent => format!(
            "What an agent has committed. Its work folder is gone. The last change was {ago}."
        ),
    };
    let texts = [
        (name, Style::new().bold()),
        (kind, Style::new()),
        (stays(entry, view), Style::new()),
        (clean(&entry.path), view.theme.dim()),
    ];
    let texts = texts.into_iter();
    texts
        .flat_map(|(text, style)| wrapped(&text, columns, style))
        .collect()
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

/// In sentences. What nobody looked into is never left out.
fn only_there(only: &OnlyAside) -> String {
    const GOING_BY: &str = "going by what was last loaded from GitHub";
    let files = only.files.as_ref();
    let files = |of: fn(&AsideFiles) -> usize| files.map_or(0, of);
    let counts = [
        (only.own.total, "commit", "commits"),
        (
            only.agent.total,
            "commit of the agent",
            "commits of the agent",
        ),
        (only.staged.total, "staged file", "staged files"),
        (files(|x| x.changed.total), "changed file", "changed files"),
        (
            files(|x| x.new.total),
            "new file or folder",
            "new files or folders",
        ),
        (
            files(|x| x.ignored.total),
            "ignored file or folder",
            "ignored files or folders",
        ),
    ];
    let counts = counts.into_iter().filter(|(number, ..)| *number > 0);
    let counts: Vec<_> = counts
        .map(|(number, one, many)| count(number, one, many))
        .collect();
    let mut texts = Vec::new();
    if !counts.is_empty() {
        texts.push(format!("Nowhere else, {GOING_BY}: {}.", counts.join(", ")));
    } else if only.is_empty() {
        texts.push(format!("Nothing would be lost with it, {GOING_BY}."));
    }
    let repos = count(only.repos.total, "other repo", "other repos");
    match (only.repos.total, &only.files) {
        (0, Some(_)) => {}
        (0, None) => texts.push("Its changed and new files aren't counted.".into()),
        (_, Some(_)) => texts.push(format!("Nobody looked into {repos} in it.")),
        (_, None) => texts.push(format!(
            "Nobody looked into {repos} in it, so its changed and new files aren't counted."
        )),
    }
    if !only.too_deep.is_empty() {
        let folders = match only.too_deep.total {
            1 => "1 folder that is very deep in it".into(),
            many => format!("{many} folders that are very deep in it"),
        };
        texts.push(format!("Nobody looked into {folders}."));
    }
    texts.join(" ")
}
