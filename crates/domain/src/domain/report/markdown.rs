//! A page as Markdown.

use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::pages::{day_of, sum};
use super::words::{address, deed, gaps, running_time};
use super::{Detail, HoursSource, Item, Page, Span, StoryPart, Who};
use crate::clean::one_line;
use crate::domain::told::THE_GAPS;
use crate::domain::{closes_nothing, work_time};

/// All that is missing in the report is named, whoever gets it.
pub fn markdown(page: &Page, detail: Detail, zone: &TimeZone) -> String {
    let mut blocks = top(page, detail);
    let stories = page.stories.iter().filter(|part| !part.is_empty(detail));
    let before = blocks.len();
    for part in stories {
        blocks.extend(Writer { page, detail, zone }.story(part));
    }
    if blocks.len() == before {
        blocks.push(page.nothing(detail).into());
    }
    blocks.join("\n\n") + "\n"
}

/// The days, and what could not be read.
pub(super) fn top(page: &Page, detail: Detail) -> Vec<String> {
    let mut blocks = vec![match page.span {
        Span::Whole { first, last } => format!("# {first} to {last}"),
        Span::Day(day) => format!("# {day}"),
    }];
    let gaps = gaps(page, detail);
    if !gaps.is_empty() {
        blocks.push(THE_GAPS.into());
        blocks.push(list(gaps.iter().map(|gap| escaped(gap))));
    }
    blocks
}

struct Writer<'a> {
    page: &'a Page,
    detail: Detail,
    zone: &'a TimeZone,
}

impl Writer<'_> {
    fn story(&self, part: &StoryPart) -> Vec<String> {
        let mut blocks = vec![heading(part)];
        blocks.extend(self.hours(part));
        let (mine, agents) = part.lists(self.detail);
        if !mine.is_empty() {
            blocks.push(list(mine.into_iter().map(|item| self.item(item))));
        }
        let ran = part.running(self.detail).iter().map(|time| {
            let day = self.day(Some(day_of(time.at, self.zone)));
            let agent = escaped(&one_line(&time.agent));
            format!("{day}{agent} ran for {}", running_time(time))
        });
        let agents = agents.into_iter().map(|item| self.item(item));
        let by_agents: Vec<String> = agents.chain(ran).collect();
        if !by_agents.is_empty() {
            blocks.push("By agents:".into());
            blocks.push(list(by_agents));
        }
        blocks
    }

    fn hours(&self, part: &StoryPart) -> Option<String> {
        if part.hours.is_empty() {
            return None;
        }
        let time = work_time(part.minutes());
        let mut notes = Vec::new();
        for (source, what) in [
            (HoursSource::Typed, "not logged in Jira"),
            (HoursSource::Unclear, "unclear whether Jira has it"),
        ] {
            let hours = part.hours.iter().filter(|hours| hours.source == source);
            let minutes = sum(hours.map(|hours| hours.minutes));
            if minutes > 0 && self.detail == Detail::All {
                notes.push(format!("{} of it {what}", work_time(minutes)));
            }
        }
        Some(if notes.is_empty() {
            format!("Time: {time}")
        } else {
            format!("Time: {time} ({})", notes.join(", "))
        })
    }

    fn item(&self, item: &Item) -> String {
        let (what, title) = deed(&item.done, self.detail);
        let title = title.map_or(String::new(), |title| after(&what, &title));
        let what = linked(&what, item.address(self.detail));
        let day = self.day(item.day(self.zone));
        let (before, after) = match (&item.who, self.detail) {
            (Who::Me, _) | (_, Detail::ForClient) => (String::new(), String::new()),
            (Who::Agent(agent), Detail::All) => {
                (format!("{}: ", escaped(&one_line(agent))), String::new())
            }
            (Who::With(agent), Detail::All) => {
                let agent = escaped(&one_line(agent));
                (String::new(), format!(" (with {agent})"))
            }
        };
        format!("{day}{before}{what}{title}{after}")
    }

    /// What stands before an entry. The page of a day has its date at the top.
    fn day(&self, day: Option<Date>) -> String {
        match (self.page.span, day) {
            (Span::Day(_), _) => String::new(),
            (Span::Whole { .. }, Some(day)) => format!("{day}: "),
            (Span::Whole { .. }, None) => "Day not known: ".into(),
        }
    }
}

fn heading(part: &StoryPart) -> String {
    let Some(story) = &part.story else {
        return "## Without a story".into();
    };
    let key = linked(&one_line(&story.key.0), address(story.link.as_deref()));
    let title = story.title.as_deref().map(one_line);
    match title.filter(|title| !title.is_empty()) {
        Some(title) => format!("## {key}: {}", escaped(&title)),
        None => format!("## {key}"),
    }
}

fn list(entries: impl IntoIterator<Item = String>) -> String {
    let entries = entries.into_iter().map(|entry| format!("- {entry}"));
    entries.collect::<Vec<_>>().join("\n")
}

pub(super) fn linked(text: &str, address: Option<&str>) -> String {
    let text = escaped(text);
    address.map_or_else(|| text.clone(), |address| format!("[{text}]({address})"))
}

/// The title behind what was done to it. Together they must not close an issue either, such
/// as with a repo that is called `fix`.
fn after(what: &str, title: &str) -> String {
    let before = closes_nothing(&format!("{what}: "));
    let both = closes_nothing(&format!("{what}: {title}"));
    let title = both.strip_prefix(&before).unwrap_or(title);
    format!(": {}", escaped(title))
}

/// The same as [`only_text`], for GitHub: there it calls nobody and closes no issue either,
/// but the number of an issue or a pull request still becomes a link.
pub(super) fn escaped(line: &str) -> String {
    let line = closes_nothing(line);
    let mut quiet = String::with_capacity(line.len());
    for (at, c) in line.char_indices() {
        quiet.push(c);
        // Nothing else keeps GitHub from telling somebody of that name.
        if c == '@' && line[at + 1..].starts_with(|next: char| !next.is_whitespace()) {
            quiet.push(' ');
        }
    }
    only_text(&quiet)
}

/// One line of text that stays only text, also for readers that know more than plain
/// Markdown, such as formulas and footnotes. It links to no address.
pub(in crate::domain) fn only_text(line: &str) -> String {
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = line.len() - digits.len();
    let mut out = String::with_capacity(line.len());
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        let rest = &line[at..];
        // At the start, these begin an entry of a list.
        let is_marker = match c {
            '-' | '+' => at == 0,
            '.' | ')' => at == digits && digits > 0,
            _ => false,
        };
        // At the end of a heading, signs like this one would disappear.
        let is_heading = c == '#' && before == ' ';
        let is_address = rest.starts_with("://") || (c == '.' && ends_with_www(&line[..at]));
        let is_form = r"\`*_[]<>|~&$^{}".contains(c);
        if is_marker || is_heading || is_address || is_form {
            out.push('\\');
        }
        out.push(c);
        before = c;
    }
    out
}

fn ends_with_www(text: &str) -> bool {
    let last = text.len().checked_sub(3).and_then(|at| text.get(at..));
    last.is_some_and(|last| last.eq_ignore_ascii_case("www"))
}
