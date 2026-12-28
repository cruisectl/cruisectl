//! Slides as Markdown, in the form that pandoc makes a presentation of.
//!
//! Each heading begins a slide. Its text stands in the left column, and the right one is the
//! place for a picture. Only the speaker sees the notes.

use std::fmt::Write as _;

use super::{Deck, PrLine, Slide, lacks_stories};
use crate::domain::pr_text::is_harmless;
use crate::domain::report::{Detail, Missing, StoryLine, Unread, one_line};

/// How many stories of a list fit on the last slide. Its notes have all of them.
const MOST_IN_LIST: usize = 6;

/// Whether the slides say which stories agents worked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentsOnSlides {
    Named,
    LeftOut,
}

impl Deck {
    /// Stories in [`Deck::dropped`] are not named: the user has to know of them before.
    pub fn markdown(&self, agents: AgentsOnSlides) -> String {
        let title = Some(one_line(&self.title)).filter(|title| !title.is_empty());
        let mut blocks = vec![heading(title.as_deref().unwrap_or("Demo"))];
        blocks.extend(self.goal.as_deref().and_then(paragraph));
        for slide in &self.slides {
            blocks.extend(slide.blocks(agents));
        }
        blocks.extend(self.last_slide(agents));
        blocks.join("\n\n") + "\n"
    }

    fn last_slide(&self, agents: AgentsOnSlides) -> Vec<String> {
        let mut gaps: Vec<String> = Vec::new();
        for unread in &self.unread {
            // Two places can lack the same.
            gaps.extend(gap(unread, agents).filter(|gap| !gaps.contains(gap)));
        }
        let has_gaps = !self.unknown.is_empty() || !gaps.is_empty();
        let title = match (self.slides.is_empty(), self.also.len(), self.next.len()) {
            (true, 0, 0) => "What was done",
            (_, 0, 0) if !has_gaps => return Vec::new(),
            (_, 1.., 0) => "What else was done",
            (_, 0, 1..) => "What comes next",
            _ => "What else was done, and what comes next",
        };
        let mut blocks = vec![heading(title)];
        if self.slides.is_empty() && self.also.is_empty() {
            let is_sure = self.unknown.is_empty() && !lacks_stories(&self.unread);
            let nothing = if is_sure {
                "No story was finished."
            } else {
                "No finished story was found in what could be read."
            };
            blocks.push(nothing.into());
        } else if self.also.is_empty() && self.next.is_empty() {
            blocks.push("Not everything could be read.".into());
        }
        let lists = [("Also done:", &self.also), ("Next:", &self.next)];
        for (name, stories) in lists {
            blocks.extend(titled(name, short_list(stories)));
        }
        let mut notes = Vec::new();
        let unknown = "Not counted as finished:";
        for (name, stories) in lists.into_iter().chain([(unknown, &self.unknown)]) {
            notes.extend(titled(name, stories.iter().map(with_link)));
        }
        let gaps = gaps.iter().map(|gap| escaped(gap));
        notes.extend(titled("Not everything could be read:", gaps));
        blocks.extend(for_speaker(notes));
        blocks
    }
}

impl Slide {
    /// Without a text of its own, a slide has the key of its story.
    pub fn title(&self) -> String {
        let better = lines(&self.better).into_iter();
        let mut titles = better.chain([one_line(&self.story.key.0)]);
        titles.next().unwrap_or_default()
    }

    fn blocks(&self, agents: AgentsOnSlides) -> Vec<String> {
        let better = lines(&self.better).into_iter().skip(1);
        let mut blocks = vec![
            heading(&self.title()),
            ":::::: columns".into(),
            "::::: column".into(),
        ];
        blocks.extend(better.map(|line| escaped(&line)));
        let for_whom = one_line(&self.for_whom);
        if !for_whom.is_empty() {
            blocks.push(escaped(&format!("For {for_whom}")));
        }
        let details = self.details.iter().filter_map(|text| paragraph(text));
        blocks.extend(list(details));
        if self.by_agent && agents == AgentsOnSlides::Named {
            blocks.push("Built with a coding agent".into());
        }
        blocks.extend([":::::".into(), "::::: column".into()]);
        blocks.extend(self.picture.as_deref().and_then(picture));
        blocks.extend([":::::".into(), "::::::".into()]);
        blocks.extend(for_speaker(self.notes()));
        blocks
    }

    fn notes(&self) -> Vec<String> {
        let show = lines(&self.show);
        let mut notes = titled("Show live:", show.iter().map(|line| escaped(line)));
        let story = linked(&self.story.key.0, self.story.link.as_deref());
        notes.push(format!("Story: {story}"));
        let link = |line: &PrLine| linked(&line.pr.to_string(), line.link.as_deref());
        let prs: Vec<String> = self.prs.iter().map(link).collect();
        let name = match prs.len() {
            0 => return notes,
            1 => "Pull request",
            _ => "Pull requests",
        };
        notes.push(format!("{name}: {}", prs.join(", ")));
        notes
    }
}

/// `None` if no slide shows what is missing. Where and why can name an agent.
fn gap(unread: &Unread, agents: AgentsOnSlides) -> Option<String> {
    let is_shown = match unread.what {
        Missing::Stories
        | Missing::Criteria
        | Missing::PullRequests
        | Missing::Finished
        | Missing::Something
        | Missing::WhoDidIt => true,
        Missing::Moves
        | Missing::Commits
        | Missing::Reviews
        | Missing::Answers
        | Missing::Deployments
        | Missing::Hours
        | Missing::RunningTime => false,
    };
    let detail = match (agents, unread.what) {
        // This only names stories.
        (AgentsOnSlides::Named, _) | (_, Missing::Finished) => Detail::All,
        (AgentsOnSlides::LeftOut, _) => Detail::ForClient,
    };
    unread.text(detail).filter(|_| is_shown)
}

fn heading(text: &str) -> String {
    format!("# {}", escaped(text))
}

fn paragraph(text: &str) -> Option<String> {
    let text = one_line(text);
    (!text.is_empty()).then(|| escaped(&text))
}

fn lines(text: &str) -> Vec<String> {
    let lines = text.lines().map(one_line);
    lines.filter(|line| !line.is_empty()).collect()
}

fn list(entries: impl Iterator<Item = String>) -> Option<String> {
    let entries: Vec<String> = entries.map(|entry| format!("- {entry}")).collect();
    (!entries.is_empty()).then(|| entries.join("\n"))
}

/// Nothing if the list is empty.
fn titled(name: &str, entries: impl Iterator<Item = String>) -> Vec<String> {
    let list = list(entries);
    list.map_or_else(Vec::new, |list| vec![name.into(), list])
}

fn for_speaker(notes: Vec<String>) -> Vec<String> {
    if notes.is_empty() {
        return notes;
    }
    let begin = ["::: notes".to_string()];
    let end = [":::".to_string()];
    begin.into_iter().chain(notes).chain(end).collect()
}

fn short_list(stories: &[StoryLine]) -> impl Iterator<Item = String> {
    let more = stories.len().saturating_sub(MOST_IN_LIST);
    let shown = stories.iter().take(MOST_IN_LIST).map(|story| {
        let key = one_line(&story.key.0);
        escaped(&title(story).map_or(key.clone(), |title| format!("{title} ({key})")))
    });
    shown.chain((more > 0).then(|| format!("and {more} more")))
}

fn with_link(story: &StoryLine) -> String {
    let key = linked(&story.key.0, story.link.as_deref());
    title(story).map_or(key.clone(), |title| format!("{key}: {}", escaped(&title)))
}

fn title(story: &StoryLine) -> Option<String> {
    let title = story.title.as_deref().map(one_line);
    title.filter(|title| !title.is_empty())
}

fn linked(text: &str, address: Option<&str>) -> String {
    let text = escaped(&one_line(text));
    match address.filter(|address| is_harmless(address)) {
        Some(address) => format!("[{text}]({address})"),
        None => text,
    }
}

/// pandoc reads this file, wherever the slides are made. So it must be the path that the
/// user chose, and never an address: `:` is written in another way, and only one `/` can
/// stand at the start.
fn picture(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    let path = match path.trim_start_matches('/') {
        rest if rest.len() < path.len() => format!("/{rest}"),
        rest => rest.into(),
    };
    let mut address = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_./~".contains(&byte) {
            address.push(byte.into());
        } else {
            let _ = write!(address, "%{byte:02X}");
        }
    }
    Some(format!("![]({address})"))
}

/// One line that stays only text for pandoc, which knows more signs than other readers.
fn escaped(line: &str) -> String {
    let number = end_of_number(line);
    let is_box = ["[ ] ", "[x] ", "[X] "]
        .iter()
        .any(|start| line.starts_with(start));
    let mut out = String::with_capacity(line.len());
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        let next = line[at + c.len_utf8()..].chars().next();
        let is_escaped = match c {
            // Two in a row would become one long dash.
            '-' => at == 0 || before == '-' || next == Some('-'),
            // The start of an entry, of a definition or of the end of the notes.
            '+' | ':' => at == 0,
            // The signs at the end of a heading would disappear.
            '#' => before == ' ' || line[at..].chars().all(|c| c == '#'),
            '.' | ')' => number == Some(at),
            c => r"\`*_[]<>|~&$^{}@".contains(c),
        };
        // Else pandoc makes a box to tick, whatever is escaped in it.
        if is_box && at == "[x]".len() {
            out.push_str("&#32;");
            before = c;
            continue;
        }
        if is_escaped {
            out.push('\\');
        }
        out.push(c);
        before = c;
    }
    out
}

/// Where the sign is that makes the start of the line the number of an entry. pandoc also
/// counts with letters, in Roman numbers and in brackets, there also with `#`.
fn end_of_number(line: &str) -> Option<usize> {
    let first = line.split(' ').next()?;
    let rest = first.strip_suffix(['.', ')'])?;
    let number = rest.strip_prefix('(').unwrap_or(rest);
    let is = |fits: fn(char) -> bool| number.chars().all(fits);
    let is_letter = number.len() == 1 && is(|c| c.is_ascii_alphabetic());
    let is_number = is(|c| c.is_ascii_digit()) || is(|c| "ivxlcdmIVXLCDM".contains(c));
    (is_letter || is_number || rest == "(#").then_some(rest.len())
}
