//! A page as sentences that an AI wrote. They stand on the entries of the page, which have
//! numbers for that, and all links come from these entries.

use serde::{Deserialize, Serialize};

use super::markdown::{escaped, linked, top};
use super::words::{address, name};
use super::{Detail, Done, Item, Missing, Page, Place, PrNames, StoryLine, Who};
use crate::clean::one_line;
use crate::domain::{PrId, StoryKey};

/// So many entries stand behind a sentence with their names.
const MOST_NAMED: usize = 5;

/// What an AI can tell about a page: neither hours nor how long agents ran.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageToTell {
    /// How much of it the AI gets to see.
    pub detail: Detail,
    pub stories: Vec<StoryToTell>,
    /// Stories that its pull requests name. The AI doesn't get them, but whoever may not
    /// read them may not read this page either.
    pub named: Vec<StoryKey>,
    /// Those of them that a pull request is about for sure, so they count as much as the
    /// stories of the page. The report can lack them, as long as the board isn't read.
    pub sure: Vec<StoryKey>,
    /// Whether something in it can belong to a story, or name one, of which nobody knows.
    pub is_unsure: bool,
}

/// Its entries are never empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryToTell {
    pub story: Option<StoryLine>,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldPage {
    /// The program that wrote it.
    pub by: String,
    pub sentences: Vec<ToldSentence>,
    /// How many sentences are left out, since nothing on the page says so.
    pub left_out: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldSentence {
    /// One line of plain text.
    pub text: String,
    /// The numbers of the entries that it tells of, from 1. There is always one.
    pub from: Vec<usize>,
}

impl Page {
    /// `names` are those of the report.
    pub fn to_tell(&self, detail: Detail, names: &[PrNames]) -> PageToTell {
        let stories = self.stories.iter().map(|part| {
            let (mine, agents) = part.lists(detail);
            let mut items: Vec<Item> = mine.into_iter().chain(agents).cloned().collect();
            items.sort_by_key(|item| (item.at.is_none(), item.at));
            StoryToTell {
                story: part.story.clone(),
                items,
            }
        });
        let stories: Vec<_> = stories.filter(|story| !story.items.is_empty()).collect();
        let (mut named, mut sure) = (Vec::new(), Vec::new());
        let mut is_unsure = false;
        for item in stories.iter().flat_map(|story| &story.items) {
            let known: Vec<_> = names.iter().filter(|x| x.is_about(&item.done)).collect();
            for names in &known {
                add(&mut named, &names.keys);
                add(&mut sure, &names.sure);
            }
            is_unsure |= self.can_name_more(&item.done, &known);
        }
        PageToTell {
            detail,
            stories,
            named,
            sure,
            is_unsure,
        }
    }

    /// Whether this can belong to a story, or name one, that nobody could read. Its own story
    /// can be known from elsewhere.
    fn can_name_more(&self, done: &Done, known: &[&PrNames]) -> bool {
        let is_known = || !known.is_empty() && known.iter().all(|names| names.is_whole);
        match done {
            Done::Moved(_) | Done::Answered(Place::Story) | Done::Deployed { .. } => false,
            // Most commits without a pull request really have none.
            Done::Committed { .. } if known.is_empty() => {
                let hides_prs = |what| {
                    let all = [Missing::Commits, Missing::PullRequests, Missing::Something];
                    all.contains(&what)
                };
                self.unread.iter().any(|unread| hides_prs(unread.what))
            }
            _ => !is_known(),
        }
    }
}

fn add(all: &mut Vec<StoryKey>, more: &[StoryKey]) {
    for key in more {
        if !all.contains(key) {
            all.push(key.clone());
        }
    }
}

impl PrNames {
    fn is_about(&self, done: &Done) -> bool {
        match done {
            Done::Committed { sha, .. } => self.commits.contains(sha),
            done => done.pr().is_some_and(|pr| {
                pr.number == self.pr.number && pr.repo.eq_ignore_ascii_case(&self.pr.repo)
            }),
        }
    }
}

impl Done {
    /// Where it was done, if that wasn't in the story.
    pub fn repo(&self) -> Option<&str> {
        match self {
            Self::Committed { repo, .. } | Self::Deployed { repo, .. } => Some(repo),
            done => done.pr().map(|pr| pr.repo.as_str()),
        }
    }

    pub fn pr(&self) -> Option<&PrId> {
        match self {
            Self::Opened { pr, .. }
            | Self::Merged { pr, .. }
            | Self::Reviewed { pr, .. }
            | Self::Answered(Place::Pr(pr)) => Some(pr),
            Self::Moved(_)
            | Self::Answered(Place::Story)
            | Self::Committed { .. }
            | Self::Deployed { .. } => None,
        }
    }
}

impl PageToTell {
    /// Each entry with its story, in the order of their numbers.
    pub fn entries(&self) -> impl Iterator<Item = (Option<&StoryLine>, &Item)> {
        let stories = self.stories.iter();
        stories.flat_map(|one| one.items.iter().map(|item| (one.story.as_ref(), item)))
    }

    fn entry(&self, number: usize) -> Option<(Option<&StoryLine>, &Item)> {
        self.entries().nth(number.checked_sub(1)?)
    }
}

impl ToldPage {
    /// How many entries no sentence tells of.
    pub fn untold(&self, of: &PageToTell) -> usize {
        let numbers = 1..=of.entries().count();
        let is_told = |number: &usize| self.sentences.iter().any(|one| one.from.contains(number));
        numbers.filter(|number| !is_told(number)).count()
    }

    /// As a file has it: with the days, with what could not be read, and with the entries
    /// behind each sentence.
    pub fn markdown(&self, page: &Page, of: &PageToTell) -> String {
        let mut blocks = top(page, of.detail);
        let mut before = None;
        for sentence in &self.sentences {
            let first = sentence.from.first().and_then(|number| of.entry(*number));
            let story = first.and_then(|(story, _)| Some(&story?.key));
            let text = with_sources(sentence, of);
            // What belongs together is one paragraph.
            match blocks.last_mut().filter(|_| before == Some(story)) {
                Some(paragraph) => {
                    paragraph.push(' ');
                    paragraph.push_str(&text);
                }
                None => blocks.push(text),
            }
            before = Some(story);
        }
        blocks.join("\n\n") + "\n"
    }
}

fn with_sources(sentence: &ToldSentence, of: &PageToTell) -> String {
    let entries = sentence.from.iter().filter_map(|number| of.entry(*number));
    let entries: Vec<_> = entries.collect();
    let mut names: Vec<String> = Vec::new();
    let mut add = |name: String| {
        if !names.contains(&name) {
            names.push(name);
        }
    };
    for story in entries.iter().filter_map(|(story, _)| *story) {
        add(linked(
            &one_line(&story.key.0),
            address(story.link.as_deref()),
        ));
    }
    if of.detail == Detail::All {
        for (_, item) in &entries {
            if let Some(name) = name(&item.done) {
                add(linked(&name, item.address(of.detail)));
            }
        }
    }
    let more = names.len().saturating_sub(MOST_NAMED);
    names.truncate(MOST_NAMED);
    if more > 0 {
        names.push(format!("{more} more"));
    }
    if of.detail == Detail::All {
        let mut agents: Vec<String> = Vec::new();
        for (_, item) in &entries {
            let agent = match &item.who {
                Who::Me => continue,
                Who::Agent(agent) => format!("by {}", escaped(&one_line(agent))),
                Who::With(agent) => format!("with {}", escaped(&one_line(agent))),
            };
            if !agents.contains(&agent) {
                agents.push(agent);
            }
        }
        names.append(&mut agents);
    }
    let text = escaped(&one_line(&sentence.text));
    if names.is_empty() {
        return text;
    }
    let names = names.join(", ");
    match text.strip_suffix('.') {
        Some(text) => format!("{text} ({names})."),
        None => format!("{text} ({names})"),
    }
}
