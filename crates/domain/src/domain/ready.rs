//! What was found out about whether an agent can start on a story, and for how
//! long that holds.

use icu_normalizer::ComposingNormalizerBorrowed;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::plain::comparable;
use super::{Linked, Missing, Readiness, RichComment, StoryDetails};
use crate::clean::clean;

mod mark;
#[cfg(test)]
mod tests;
mod without_ai;

pub use mark::{Holds, StoryMark};
pub use without_ai::readiness_without_ai;

/// Changes with what is hashed. All saved answers become old then.
const FORM: &str = "story 1";

/// Tells whether a story still says the same, once by its title, description and
/// criteria alone, and once with its comments, any of which can hold an answer.
///
/// The look of the text doesn't count, nor do kinds of white space, white space
/// at the end of lines, ticks and the names of mentioned people. Take it from
/// what Jira gave, because these names can't be told apart after details were
/// sent.
///
/// Nobody notices when a picture in a text is swapped for another one, or when
/// something changes in a part that was too long to read. Of attached files only
/// the name and the size count, and of linked stories only how and where they stand.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fingerprint {
    /// Of the title, the description and the criteria.
    text: String,
    /// Of the comments, the files and the linked stories too.
    all: String,
}

impl Fingerprint {
    /// So many of the newest comments are compared by their text, because a
    /// quick reading of a story has no more. Of older ones only the number
    /// counts.
    pub const COMMENTS: usize = 100;

    /// Like [`Fingerprint::of_details`], with the title of the story.
    #[cfg(any(test, feature = "testing"))]
    pub fn of(story: &super::Story, details: &StoryDetails) -> Self {
        Self::with_title(&story.title, details)
    }

    /// Take the details as a whole. If the comments could not be read, this can
    /// be another one than before, although nobody changed the story.
    pub fn of_details(details: &StoryDetails) -> Self {
        Self::with_title(&details.title, details)
    }

    /// Whether both have the same title, description and criteria.
    pub fn has_same_text(&self, other: &Self) -> bool {
        self.text == other.text
    }

    fn with_title(title: &str, details: &StoryDetails) -> Self {
        let read = &details.comments;
        let newest = &read[read.len().saturating_sub(Self::COMMENTS)..];
        let count = to_u64(read.len()).saturating_add(details.older_comments);
        let comments: Vec<_> = newest
            .iter()
            .map(|comment| comparable(&comment.text))
            .collect();

        let mut data = Vec::new();
        add(&mut data, FORM);
        add(&mut data, title);
        add(&mut data, &comparable(&details.description));
        // Those of the description count there.
        if !details.has_criteria_in_description() {
            add_all(&mut data, &details.criteria);
        }
        let text = hash(&data);
        data.extend(count.to_be_bytes());
        add_all(&mut data, &comments);
        add_around(&mut data, details);
        Self {
            text,
            all: hash(&data),
        }
    }
}

/// In hexadecimal digits.
fn hash(data: &[u8]) -> String {
    let bytes = Sha256::digest(data);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Files and other stories. A story without them has the same hash as before they counted.
/// Their order says nothing, and nobody promises that Jira keeps it.
fn add_around(data: &mut Vec<u8>, details: &StoryDetails) {
    let files = details.attachments.iter();
    let mut files: Vec<_> = files
        .map(|file| format!("{} {}", file.size, file.name))
        .collect();
    files.sort_unstable();
    let stories = |all: &[Linked]| -> Vec<String> {
        let parts = |one: &Linked| [one.key.0.clone(), one.relation.clone(), one.status.clone()];
        let mut stories: Vec<_> = all.iter().map(parts).collect();
        stories.sort_unstable();
        stories.into_iter().flatten().collect()
    };
    for (name, texts) in [
        ("files", files),
        ("subtasks", stories(&details.subtasks)),
        ("links", stories(&details.links)),
    ] {
        if !texts.is_empty() {
            add(data, name);
            add_all(data, &texts);
        }
    }
}

fn add_all(data: &mut Vec<u8>, texts: &[String]) {
    data.extend(to_u64(texts.len()).to_be_bytes());
    for text in texts {
        add(data, text);
    }
}

/// With its length before it, so that no text can pass for the end of one and
/// the start of the next.
fn add(data: &mut Vec<u8>, text: &str) {
    let text = ComposingNormalizerBorrowed::new_nfc().normalize(text);
    let is_space = |c: char| c.is_whitespace() && c != '\n';
    let text = text.replace(is_space, " ");
    let lines: Vec<_> = text.split('\n').map(str::trim_end).collect();
    let text = lines.join("\n");
    let text = text.trim_end();
    data.extend(to_u64(text.len()).to_be_bytes());
    data.extend(text.as_bytes());
}

fn to_u64(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// The default is that nobody knows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyAnswer {
    pub readiness: Readiness,
    /// Drafts for the user, who can change them and then ask the team.
    pub questions: Vec<String>,
}

impl Default for ReadyAnswer {
    fn default() -> Self {
        Readiness::Unknown.into()
    }
}

impl ReadyAnswer {
    /// The open questions in Markdown. Without a word of ours, since they are in the language
    /// of the story.
    pub fn questions_as_comment(&self) -> String {
        let questions = self.questions.iter().map(|question| clean(question));
        let questions = questions.filter(|question| !question.trim().is_empty());
        let lines = (1..).zip(questions);
        let lines = lines.map(|(number, question)| format!("{number}. {question}"));
        lines.collect::<Vec<_>>().join("\n")
    }
}

impl From<Readiness> for ReadyAnswer {
    fn from(readiness: Readiness) -> Self {
        Self {
            readiness,
            questions: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadyBy {
    Rules,
    /// The name of the AI program.
    Agent(String),
    Me,
}

/// A part of a story that the AI didn't get.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeftOut {
    Title,
    Description,
    Criteria,
    Comments,
    OlderComments,
    Guide,
    /// It has something that can't be read here.
    InDescription(Missing),
    /// One of the newest has something that can't be read here.
    InComments(Missing),
}

impl LeftOut {
    /// Whether something in it could say that nobody may start yet.
    fn can_matter(self) -> bool {
        !matches!(self, Self::OlderComments | Self::Guide)
    }

    /// For the user and for the AI.
    pub fn words(self) -> String {
        match self {
            Self::Title => "the end of the title".into(),
            Self::Description => "the end of the description".into(),
            Self::Criteria => "some acceptance criteria".into(),
            Self::Comments => "parts of the newest comments".into(),
            Self::OlderComments => "older comments".into(),
            Self::Guide => "the end of the repository's guide".into(),
            Self::InDescription(missing) => format!("{} in the description", missing.words()),
            Self::InComments(missing) => format!("{} in a comment", missing.words()),
        }
    }

    /// Why this can't be read, if it isn't because of its length.
    fn problem(self) -> Option<String> {
        let (place, missing) = match self {
            Self::InDescription(missing) => ("The description", missing),
            Self::InComments(missing) => ("A comment", missing),
            _ => return None,
        };
        let what = missing.words();
        Some(format!("{place} has {what} that can't be read here."))
    }
}

/// Why nobody can say that the story is ready.
fn unread(left_out: &[LeftOut]) -> Option<String> {
    let parts = left_out.iter().copied().filter(|part| part.can_matter());
    let (missing, long): (Vec<_>, Vec<_>) = parts.partition(|part| part.problem().is_some());
    if missing.is_empty() && long.is_empty() {
        return None;
    }
    let mut sentences: Vec<_> = missing.into_iter().filter_map(LeftOut::problem).collect();
    if !long.is_empty() {
        let words: Vec<_> = long.iter().map(|part| part.words()).collect();
        let words = words.join(", ");
        sentences.push(format!(
            "The story is too long to check as a whole: the AI didn't read {words}."
        ));
    }
    let advice = if long.iter().all(|part| *part == LeftOut::Comments) {
        "Put what counts into the description, or decide yourself."
    } else {
        "Shorten the story, or decide yourself."
    };
    sentences.push(advice.into());
    Some(sentences.join(" "))
}

/// Whether the open questions are in Jira.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AskedInJira {
    /// Jira has the user's comment with them, but nobody has read the story since.
    Sent,
    /// The story that the answer is about has that comment.
    There,
}

/// Without spaces and the signs that Jira makes a format of. What Markdown says and what
/// Jira shows then read the same.
fn unformatted(text: &str) -> String {
    let is_format = |c: char| c.is_whitespace() || "*_~`\\[]()<>".contains(c);
    text.chars().filter(|c| !is_format(*c)).collect()
}

/// An answer about one state of a story.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyRecord {
    /// The story as it was read for this answer, and not as it was afterwards.
    pub story: Fingerprint,
    pub answer: ReadyAnswer,
    pub by: ReadyBy,
    pub at: Timestamp,
    /// What the AI didn't get to read.
    pub left_out: Vec<LeftOut>,
    /// The repo whose code the AI could look at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// When the story had changed for the last time as it was read. Then nobody has to
    /// read it again to know that it is still the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<AskedInJira>,
    /// What an AI had said before the user spoke. It counts again if they take their word
    /// back, because it was paid for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Box<ReadyRecord>>,
}

impl ReadyRecord {
    pub fn by_rules(story: Fingerprint, readiness: Readiness, at: Timestamp) -> Self {
        Self {
            story,
            answer: readiness.into(),
            by: ReadyBy::Rules,
            at,
            left_out: Vec::new(),
            repo: None,
            updated: None,
            asked: None,
            before: None,
        }
    }

    /// The user's own word. With [`Readiness::Unknown`] they take it back.
    pub fn by_me(story: Fingerprint, readiness: Readiness, at: Timestamp) -> Self {
        Self {
            by: ReadyBy::Me,
            ..Self::by_rules(story, readiness, at)
        }
    }

    /// A story isn't ready if the AI didn't read all that could stop it.
    pub fn by_agent(
        story: Fingerprint,
        name: String,
        answer: ReadyAnswer,
        left_out: Vec<LeftOut>,
        at: Timestamp,
    ) -> Self {
        let readiness = match answer.readiness {
            Readiness::Ready => unread(&left_out).map_or(Readiness::Ready, Readiness::Unclear),
            other => other,
        };
        Self {
            story,
            answer: ReadyAnswer {
                readiness,
                ..answer
            },
            by: ReadyBy::Agent(name),
            at,
            left_out,
            repo: None,
            updated: None,
            asked: None,
            before: None,
        }
    }

    #[must_use]
    pub fn with_updated(self, updated: Option<Timestamp>) -> Self {
        Self { updated, ..self }
    }

    /// The user's word in the place of what was `kept` until now. If they take it back, the
    /// last answer of an AI is there again.
    #[must_use]
    pub fn over(self, kept: Option<Self>) -> Self {
        let before = kept.and_then(|kept| match kept.by {
            ReadyBy::Agent(_) => Some(kept),
            ReadyBy::Me => kept.before.map(|before| *before),
            ReadyBy::Rules => None,
        });
        match before {
            Some(before) if self.answer.readiness == Readiness::Unknown => {
                // The board can still have the time of the text that an old answer is about.
                // Without a time it doesn't count before somebody has read that text again.
                let is_same = before.is_about(&self.story);
                let updated = self.updated.filter(|_| is_same);
                before.with_updated(updated)
            }
            before => Self {
                before: before.map(Box::new),
                ..self
            },
        }
    }

    /// Whether the user has sent the open questions just as they stood in the form. Any
    /// other word can be the answer to one. `text` is Markdown.
    pub fn is_asked_by(&self, text: &str) -> bool {
        let questions = self.answer.questions_as_comment();
        !questions.is_empty() && text.trim() == questions.trim()
    }

    /// The same answer about the story with the user's comment that only has the questions.
    /// `None` if anything else has changed, because that can be an answer.
    #[must_use]
    pub fn with_questions_in(&self, now: &StoryDetails, me: &str) -> Option<Self> {
        if self.asked != Some(AskedInJira::Sent) || now.comments_problem.is_some() || me.is_empty()
        {
            return None;
        }
        let is_mine = |comment: &RichComment| comment.author.id == me;
        let mut before = now.clone();
        let last = before.comments.iter().rposition(is_mine)?;
        let comment = before.comments.remove(last);
        // It can have been changed in Jira already, or be another one.
        let asks = unformatted(&self.answer.questions_as_comment());
        if unformatted(&comparable(&comment.text)) != asks {
            return None;
        }
        (self.story == Fingerprint::of_details(&before)).then(|| Self {
            story: Fingerprint::of_details(now),
            updated: now.updated,
            asked: Some(AskedInJira::There),
            ..self.clone()
        })
    }

    /// The AI could look at the code of this repo.
    #[must_use]
    pub fn with_repo(self, repo: &str) -> Self {
        Self {
            repo: Some(repo.into()),
            ..self
        }
    }

    /// Whether it counts for this repo. What an AI says depends on the code, but our rules
    /// and the user speak about the story alone.
    pub fn is_for(&self, repo: &str) -> bool {
        match self.by {
            ReadyBy::Agent(_) => {
                let known = self.repo.as_deref();
                known.is_some_and(|known| known.eq_ignore_ascii_case(repo))
            }
            ReadyBy::Rules | ReadyBy::Me => true,
        }
    }

    /// Whether the story, as it is `now`, is the one that this is about. A new
    /// comment only ends the answer of an AI, which may have asked for it.
    pub fn is_about(&self, now: &Fingerprint) -> bool {
        match self.by {
            ReadyBy::Agent(_) => self.story == *now,
            ReadyBy::Rules | ReadyBy::Me => self.story.text == now.text,
        }
    }

    /// What this says about the story as it is `now`.
    pub fn readiness(&self, now: &Fingerprint) -> Readiness {
        if self.is_about(now) {
            self.answer.readiness.clone()
        } else {
            Readiness::Unknown
        }
    }

    /// Whether this came while somebody found out `other`, and is about another state of the
    /// story, which may be a newer one. `before` is what was known when they began.
    pub fn is_newer_than(&self, other: &Self, before: Option<&Self>) -> bool {
        !self.is_about(&other.story) && Some(self) != before
    }

    /// Which of the two to keep: this new one or the one from before. The
    /// user's word stays until the story changes or they say something else, and
    /// what is known stays if this one says that nobody knows. An answer about
    /// another state of the story is of no use to anybody.
    #[must_use]
    pub fn or_kept(self, kept: Option<Self>, now: &Fingerprint) -> Option<Self> {
        let is_known = |record: &Self| record.readiness(now) != Readiness::Unknown;
        let is_beaten = self.by != ReadyBy::Me
            && kept
                .as_ref()
                .is_some_and(|kept| is_known(kept) && (kept.by == ReadyBy::Me || !is_known(&self)));
        if is_beaten || !self.is_about(now) {
            kept
        } else {
            Some(self)
        }
    }
}
