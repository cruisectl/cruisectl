//! The page of one repo: its points, and all about the one under the cursor.

use std::collections::HashSet;

use jiff::Timestamp;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::rows::{self, name_of};
use crate::domain::repo_check::{
    LastRun, RanPart, RepoNeed, RepoPage, RepoPoint, RepoPointState, RepoWay, stops_agents,
};
use crate::domain::work::TestsEnd;
use crate::domain::{BAR, Subject};
use crate::ui::screens::View;
use crate::ui::screens::above::draw_texts_above;
use crate::ui::screens::list::ListState;
use crate::ui::screens::table::{Column, Group, Table};
use crate::ui::screens::words::{NO_MEMORY_LIMIT, age, duration};
use crate::ui::signs::{LOOK, UNSURE};
use crate::ui::text::{clean, fit, pad, wrap};
use crate::ui::theme::{Theme, Tone};

const COLUMNS: [Column; 3] = [Column::Sign, Column::Name, Column::Left];
const NO_SANDBOX: &str = "No agent starts here without the sandbox.";
const MORE: &str = "A larger window shows more.";
/// The names of the texts below the list.
const LABELS: usize = 10;
/// So much stays for them, however small the window is.
const LEAST_BELOW: u16 = 7;

pub fn draw(
    frame: &mut Frame,
    area: Rect,
    view: &View,
    (repo, points): (&str, &ListState<RepoNeed>),
) {
    let theme = view.theme;
    let at = Subject::Repo(repo.into());
    let page = view.looks.repo(repo);
    let mut above: Vec<_> = view.looks.state(&at, view.now, theme).into_iter().collect();
    let is_stopped = page.is_some_and(|page| stops_agents(&page.points));
    above.extend(is_stopped.then(|| (format!("{LOOK} {NO_SANDBOX}"), theme.warning())));
    let Some(page) = page else {
        let title = Line::styled(clean(repo), theme.title());
        let [first, rest] =
            Layout::vertical([Constraint::Length(2), Constraint::Fill(1)]).areas(area);
        frame.render_widget(title, first);
        draw_texts_above(frame, rest, above);
        return;
    };
    let area = draw_texts_above(frame, area, above);
    let entries = rows::points(page);
    // With the name of the repo above them, and a row for the filter.
    let rows = entries.len() + 1 + usize::from(points.is_filtered());
    let most = area.height.saturating_sub(LEAST_BELOW).max(area.height / 2);
    let height = u16::try_from(rows).unwrap_or(u16::MAX).min(most);
    let [list, _, below] = Layout::vertical([
        Constraint::Length(height),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    let groups = [Group {
        name: clean(&page.repo),
        note: String::new(),
        entries,
        empty: "",
    }];
    let table = Table {
        list: points,
        groups: &groups,
        columns: &COLUMNS,
        empty: None,
        wraps: false,
    };
    table.draw(frame, list, view, |row| row.cells(theme));
    let Some(point) = points.current().and_then(|what| page.point(what)) else {
        return;
    };
    let (width, height) = (usize::from(below.width), usize::from(below.height));
    let more = Line::styled(MORE, theme.dim());
    let mut lines = about(point, page, (width, view.now, theme));
    if point.what == RepoNeed::MainRun {
        let written = output(page, width, theme);
        let room = height.saturating_sub(lines.len() + 1);
        let is_whole = written.len() <= room;
        if !written.is_empty() {
            lines.push(if is_whole {
                Line::default()
            } else {
                more.clone()
            });
            let start = written.len().saturating_sub(room);
            lines.extend(written.into_iter().skip(start));
        }
    }
    if lines.len() > height && height > 0 {
        lines.truncate(height - 1);
        lines.push(more);
    }
    frame.render_widget(Paragraph::new(lines), below);
}

fn about(
    point: &RepoPoint,
    page: &RepoPage,
    (width, now, theme): (usize, Timestamp, Theme),
) -> Vec<Line<'static>> {
    let mut lines = vec![Line::styled(name_of(point.what), theme.title())];
    let mut say = |label: &str, text: &str, style: Style| {
        lines.extend(labeled((label, text), width, style, theme));
    };
    say("Why", &point.why, Style::new());
    if let RepoPointState::NotRead(why) = &point.state {
        say("Not read", &format!("{UNSURE} {why}"), Style::new());
    }
    if let Some(help) = &point.help {
        say("Next", help, Style::new());
    }
    if let Some(RepoWay::Setting(line)) = &point.way {
        say("Setting", line, theme.key());
    }
    if point.what != RepoNeed::MainRun {
        return lines;
    }
    if let Some(running) = &page.runs.now {
        let since = age(now, running.since);
        let is_this = running.repo.eq_ignore_ascii_case(&page.repo);
        let text = if is_this {
            format!("The setup and the tests run on the main branch, since {since}.")
        } else {
            let other = clean(&running.repo);
            format!("The tests of {other} run right now. Only one repo is tested at a time.")
        };
        say("Now", &text, theme.word(Tone::Busy));
    }
    if let Some(why) = &page.runs.problem {
        say("Problem", &format!("{LOOK} {why}"), theme.warning());
    }
    if let Some(last) = &page.runs.last {
        say("Last run", &how_it_went(last, now), Style::new());
        let parts = || last.setup.iter().chain(&last.tests);
        let mut blocked: Vec<_> = parts().flat_map(|part| &part.seen.blocked).collect();
        let mut seen = HashSet::new();
        blocked.retain(|text| seen.insert(*text));
        for text in blocked {
            say("", &format!("{LOOK} {text}"), theme.warning());
        }
        if parts().any(|part| part.seen.is_memory_open) {
            say("", &format!("{LOOK} {NO_MEMORY_LIMIT}"), theme.warning());
        }
    }
    lines
}

/// A text with its name on the left. Marks around code become a color.
fn labeled(
    (label, text): (&str, &str),
    width: usize,
    style: Style,
    theme: Theme,
) -> Vec<Line<'static>> {
    let mut label = pad(label, LABELS);
    let mut is_code = false;
    let rows = wrap(&clean(text), width.saturating_sub(LABELS));
    let line = |row: String| {
        let mut spans = vec![Span::styled(label.clone(), theme.dim())];
        label = " ".repeat(LABELS);
        for (at, part) in row.split('`').enumerate() {
            if at > 0 {
                is_code = !is_code;
            }
            let style = if is_code { theme.key() } else { style };
            spans.push(Span::styled(part.to_owned(), style));
        }
        Line::from(spans)
    };
    rows.into_iter().map(line).collect()
}

fn how_it_went(last: &LastRun, now: Timestamp) -> String {
    let commit: String = clean(&last.commit.0).chars().take(7).collect();
    let when = match age(now, last.at).as_str() {
        "now" => "Just now".to_owned(),
        age => format!("{age} ago"),
    };
    let part = |name: &str, part: &RanPart| {
        let took = duration(u32::try_from(part.seconds).unwrap_or(u32::MAX));
        let how = match part.seen.how {
            TestsEnd::Passed => format!("passed after {took}"),
            TestsEnd::Code(code) => format!("failed with exit code {code} after {took}"),
            TestsEnd::Signal => format!("ended from outside after {took}"),
            TestsEnd::OutOfMemory(_) => format!("ran out of memory after {took}"),
            TestsEnd::TimeUp => format!("took too long, more than {took}"),
            TestsEnd::NotRun => "didn't start".into(),
        };
        format!("{name} {how}")
    };
    let setup = last.setup.as_ref().map(|setup| part("setup", setup));
    let tests = last.tests.as_ref().map(|tests| part("tests", tests));
    let parts: Vec<String> = setup.into_iter().chain(tests).collect();
    format!("{when}, on commit {commit}: {}.", parts.join(", "))
}

/// The end of what the run wrote.
fn output(page: &RepoPage, width: usize, theme: Theme) -> Vec<Line<'static>> {
    let last = page.runs.last.as_ref();
    let Some(part) = last.and_then(|last| last.last_part()) else {
        return Vec::new();
    };
    let line = |text: &str| {
        let text = fit(&clean(text), width.saturating_sub(2));
        Line::from(vec![
            Span::styled(format!("{BAR} "), theme.line()),
            Span::raw(text),
        ])
    };
    part.seen.output.trim_end().lines().map(line).collect()
}
