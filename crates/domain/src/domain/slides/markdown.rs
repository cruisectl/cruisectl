//! Slides as Markdown, in the form that pandoc makes a presentation of.
//!
//! Each heading begins a slide. If it has a picture, that stands beside the text. What doesn't
//! fit goes to the notes, which only the speaker sees.

use std::fmt::Write as _;

use super::room::{FittingList, SlideRoom, shortened};
use super::{Deck, PrLine, Slide, lacks_stories};
use crate::clean::one_line;
use crate::columns::width;
use crate::domain::pr_text::is_harmless;
use crate::domain::report::{Detail, Missing, StoryLine, Unread};
use crate::domain::told::{HAS_GAPS, THE_GAPS};

/// How many stories of a list fit on the last slide. Its notes have all of them.
const MOST_IN_LIST: usize = 6;
/// In columns, so that it is one line. On the last slide, this is with the key of the story.
const LONGEST_ENTRY: usize = 46;
/// So much of the title of a story stays beside a long key.
const SHORTEST_TITLE: usize = 16;
/// In lines, so that five stories fit below it.
const LONGEST_GOAL: usize = 2;
/// In lines, so that the user's other words fit too.
const LONGEST_FOR_WHOM: usize = 2;
const BY_AGENT: &str = "Built with a coding agent";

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
        let mut blocks = self.first_slide(title.as_deref().unwrap_or("Demo"));
        for slide in &self.slides {
            blocks.extend(slide.blocks(agents));
        }
        blocks.extend(self.last_slide(agents));
        blocks.join("\n\n") + "\n"
    }

    /// Says what is to come.
    fn first_slide(&self, title: &str) -> Vec<String> {
        let mut room = SlideRoom::WHOLE;
        let mut unfit = Vec::new();
        let mut blocks = vec![title_of(title, &mut unfit)];
        let goal = self.goal.as_deref().map(one_line).unwrap_or_default();
        blocks.extend(own_words(&goal, LONGEST_GOAL, &mut room, &mut unfit));
        let titles: Vec<String> = self.slides.iter().map(Slide::title).collect();
        let short = titles.iter().map(|title| shortened(title, LONGEST_ENTRY));
        let fitting = room.take_list(&short.collect::<Vec<_>>(), usize::MAX);
        blocks.extend(short_list(&fitting));
        let mut notes = not_whole(&unfit);
        if fitting.shown != titles {
            let titles = titles.iter().map(|title| escaped(title));
            notes.extend(titled("All stories:", titles));
        }
        blocks.extend(for_speaker(notes));
        blocks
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
        let mut room = SlideRoom::WHOLE;
        let mut say = |text: &str| {
            room.take(text);
            blocks.push(text.into());
        };
        if self.slides.is_empty() && self.also.is_empty() {
            let is_sure = self.unknown.is_empty() && !lacks_stories(&self.unread);
            let nothing = if is_sure {
                "No story was finished."
            } else {
                "No finished story was found in what could be read."
            };
            say(nothing);
        } else if self.also.is_empty() && self.next.is_empty() {
            say(HAS_GAPS);
        }
        let lists = [("Also done:", &self.also), ("Next:", &self.next)];
        let list = |name: &str, stories: &[StoryLine], mut room: SlideRoom| {
            let entries: Vec<String> = stories.iter().map(on_slide).collect();
            room.take(name);
            let list = short_list(&room.take_list(&entries, MOST_IN_LIST));
            list.map_or_else(Vec::new, |list| vec![name.into(), list])
        };
        if lists.iter().all(|(_, stories)| !stories.is_empty()) {
            let [left, right] = lists.map(|(name, stories)| list(name, stories, SlideRoom::HALF));
            blocks.extend(columns(left, right));
        } else {
            for (name, stories) in lists {
                blocks.extend(list(name, stories, room));
            }
        }
        let mut notes = Vec::new();
        let unknown = "Not counted as finished:";
        for (name, stories) in lists.into_iter().chain([(unknown, &self.unknown)]) {
            notes.extend(titled(name, stories.iter().map(with_link)));
        }
        let gaps = gaps.iter().map(|gap| escaped(gap));
        notes.extend(titled(THE_GAPS, gaps));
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
        let picture = self.picture.as_deref().and_then(picture);
        let room = match picture {
            Some(_) => SlideRoom::HALF,
            None => SlideRoom::WHOLE,
        };
        let mut unfit = Vec::new();
        let mut blocks = vec![title_of(&self.title(), &mut unfit)];
        let text = self.text(agents, room, &mut unfit);
        match picture {
            Some(picture) => blocks.extend(columns(text, vec![picture])),
            None => blocks.extend(text),
        }
        // By itself, the speaker has the criteria there already.
        let show = lines(&self.show);
        unfit.retain(|text| !show.contains(text));
        let mut notes = self.notes();
        notes.extend(not_whole(&unfit));
        blocks.extend(for_speaker(notes));
        blocks
    }

    /// What isn't whole on the slide is added to `unfit`. The short lines get their room first.
    fn text(
        &self,
        agents: AgentsOnSlides,
        mut room: SlideRoom,
        unfit: &mut Vec<String>,
    ) -> Vec<String> {
        let by_agent = self.by_agent && agents == AgentsOnSlides::Named;
        let by_agent = by_agent.then(|| BY_AGENT.to_string());
        if by_agent.is_some() {
            room.take(BY_AGENT);
        }
        let for_whom = one_line(&self.for_whom);
        let for_whom = (!for_whom.is_empty()).then(|| format!("For {for_whom}"));
        let for_whom =
            for_whom.and_then(|text| own_words(&text, LONGEST_FOR_WHOM, &mut room, unfit));

        let better = lines(&self.better).into_iter().skip(1);
        let better = better.filter_map(|line| own_words(&line, usize::MAX, &mut room, unfit));
        let mut blocks: Vec<String> = better.collect();
        blocks.extend(for_whom);

        let details = self.details.iter().map(|text| one_line(text));
        let details: Vec<String> = details.filter(|text| !text.is_empty()).collect();
        let fitting = room.take_list(&details, usize::MAX);
        blocks.extend(short_list(&fitting));
        unfit.extend_from_slice(&details[fitting.whole..]);
        blocks.extend(by_agent);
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

/// The heading of a slide. A long one is only whole in the notes.
fn title_of(title: &str, unfit: &mut Vec<String>) -> String {
    let mut room = SlideRoom::TITLE;
    let short = room.take_start(title, usize::MAX).unwrap_or_default();
    if short != title {
        unfit.push(title.into());
    }
    heading(&short)
}

/// A paragraph, or as much of it as fits in so many lines. Then `unfit` gets all of it.
fn own_words(
    text: &str,
    most: usize,
    room: &mut SlideRoom,
    unfit: &mut Vec<String>,
) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let start = room.take_start(text, most);
    if start.as_deref() != Some(text) {
        unfit.push(text.into());
    }
    start.map(|start| escaped(&start))
}

/// With how many more there are. `None` if there is nothing to show.
fn short_list(fitting: &FittingList) -> Option<String> {
    let FittingList { shown, hidden, .. } = fitting;
    let more = (*hidden > 0 && !shown.is_empty()).then(|| format!("and {hidden} more"));
    list(shown.iter().map(|entry| escaped(entry)).chain(more))
}

fn columns(left: Vec<String>, right: Vec<String>) -> Vec<String> {
    let [begin, end] = ["::::: column", ":::::"].map(String::from);
    let mut blocks = vec![":::::: columns".into()];
    for column in [left, right] {
        blocks.push(begin.clone());
        blocks.extend(column);
        blocks.push(end.clone());
    }
    blocks.push("::::::".into());
    blocks
}

fn not_whole(unfit: &[String]) -> Vec<String> {
    titled(
        "Not whole on the slide:",
        unfit.iter().map(|text| escaped(text)),
    )
}

/// In one line of a slide, or in two of a column.
fn on_slide(story: &StoryLine) -> String {
    let key = one_line(&story.key.0);
    let Some(title) = title(story) else {
        return key;
    };
    let most = LONGEST_ENTRY.saturating_sub(width(&key) + " ()".len());
    let title = shortened(&title, most.max(SHORTEST_TITLE));
    format!("{title} ({key})")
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
