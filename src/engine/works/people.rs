//! Whose answers below the comment of an AI count, and which of them the user has to read.
//!
//! In a public repo, everybody can write below a comment. An agent that is told of "leave it
//! as it is" would believe that, so it only gets the words of the user and of people who may
//! change the repo. Whether a colleague speaks for the comment or against it, no program can
//! tell for sure. So the user decides about it first.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::bots::{NotKnown, Readers};
use super::words::Words;
use crate::domain::work::{Answerer, Open};
use crate::domain::{Person, Remark, RemarkHead, RemarkId, Same, SeenRemark, Talk, ThreadId};
use crate::ports::{GitHub, PortError};

/// So many people hardly ever write below the open comments of one pull request. Each one
/// more takes a request at each look, so the others count as unknown.
const MOST_PEOPLE: usize = 20;

/// What was said about the comments of a pull request, without the texts.
pub(super) struct Below<'a> {
    pub heads: &'a [RemarkHead],
    /// An AI says the same again in a new thread, and what was answered to it still counts.
    pub same: &'a Same,
    /// The ID of the user, if it is known.
    pub me: Option<&'a str>,
}

impl<'a> Below<'a> {
    /// What people have written below this comment of an AI and below those that say the same,
    /// the oldest first.
    fn answers(&self, comment: &RemarkId) -> Vec<&'a RemarkHead> {
        let mut threads: HashSet<&ThreadId> = HashSet::new();
        let mut answers = Vec::new();
        for head in self.heads {
            let Some(thread) = &head.thread else {
                continue;
            };
            if self.same.are(comment, &head.id) {
                threads.insert(&thread.id);
            } else if !head.from_ai && threads.contains(&thread.id) {
                // What a person has written before the comment doesn't answer it.
                answers.push(head);
            }
        }
        answers.sort_by_key(|head| head.at);
        answers
    }

    /// How many more answers there can be that nobody has read.
    pub fn unread(&self, comment: &RemarkId) -> usize {
        let heads = self.heads.iter();
        let same = heads.filter(|head| self.same.are(comment, &head.id));
        let threads = same.filter_map(|head| head.thread.as_ref());
        threads.map(|thread| thread.unread).sum()
    }

    /// The comment and its answers. `None` if it isn't there.
    pub fn all_of(
        &self,
        comment: &RemarkId,
    ) -> Option<(SeenRemark, Vec<(SeenRemark, &'a RemarkHead)>)> {
        let found = self.heads.iter().find(|head| head.id == *comment)?;
        let answers = self.answers(comment).into_iter();
        let answers = answers.map(|head| (as_seen(head), head));
        Some((as_seen(found), answers.collect()))
    }

    pub fn is_me(&self, person: &Person) -> bool {
        self.me == Some(person.id.as_str())
    }

    /// Whether these are the words of the user. Whoever may change the comment of an AI may
    /// also change theirs, so an answer that somebody else has changed is none of the user.
    pub fn is_mine(&self, head: &RemarkHead) -> bool {
        self.is_me(&head.author) && head.edited_by.is_none()
    }

    /// Those that the user hasn't heard of. What was there before the user has written
    /// something in the same thread is known to them: it stands right above. `heard` has what
    /// they have read when they decided about the comment.
    fn unheard(&self, comment: &RemarkId, heard: &[SeenRemark]) -> Vec<&'a RemarkHead> {
        let mut answers = self.answers(comment);
        let mut last: HashMap<Option<&ThreadId>, Timestamp> = HashMap::new();
        let thread = |head: &'a RemarkHead| head.thread.as_ref().map(|thread| &thread.id);
        for head in answers.iter().filter(|head| self.is_mine(head)) {
            // The newest one comes last. While they wrote it, they only knew what was sent.
            last.insert(thread(head), head.at);
        }
        let is_new = |head: &'a RemarkHead| {
            let last = last.get(&thread(head));
            last.is_none_or(|last| shown(head).is_none_or(|shown| shown >= *last))
        };
        answers.retain(|head| !self.is_mine(head) && is_new(head));
        answers.retain(|head| !heard.contains(&as_seen(head)));
        answers
    }

    /// Everybody but the user whose words count for these comments, in the order of the pull
    /// request: whoever is among the first ones of all comments is it of a part of them too.
    pub fn others(&self, comments: &[RemarkId], readers: &Readers) -> Vec<&'a Person> {
        let answers = comments.iter().flat_map(|comment| self.answers(comment));
        let mut words: HashSet<&RemarkId> = answers.map(|head| &head.id).collect();
        if matches!(readers, Readers::Everybody { .. }) {
            words.extend(self.people_in(comments).map(|head| &head.id));
        }
        let mut known = HashSet::new();
        let heads = self.heads.iter().filter(|head| words.contains(&head.id));
        let people = heads.flat_map(|head| [&head.author].into_iter().chain(&head.edited_by));
        people
            .filter(|person| !self.is_me(person) && known.insert(person.id.as_str()))
            .collect()
    }

    /// The comments that the user has to decide about, since somebody has answered them who
    /// may have a say in it, or since they can hold the words of a stranger.
    pub fn asked(
        &self,
        comments: &[RemarkId],
        heard: &HashMap<RemarkId, Heard>,
        people: &People,
    ) -> Vec<RemarkId> {
        let echoes = self.unread_echoes(comments, heard, people);
        let is_asked = |comment: &&RemarkId| {
            let heard = heard.get(*comment);
            let (answers, unread) = heard.map_or((&[][..], 0), |heard| {
                (heard.answers.as_slice(), heard.unread)
            });
            // What the user has written there can have been against the comment.
            let has_say = |head: &RemarkHead| {
                self.is_me(&head.author) || people.who_wrote(head) != Answerer::Reader
            };
            let mut unheard = self.unheard(comment, answers).into_iter();
            // Nobody knows who has written those that nobody has read.
            self.unread(comment) > unread || unheard.any(has_say) || echoes.contains(comment)
        };
        comments.iter().filter(is_asked).cloned().collect()
    }
}

/// The answers that were there to read when the user has decided about a comment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Heard {
    #[serde(default, rename = "heard", skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<SeenRemark>,
    /// How many more there were, which the user could only read on GitHub.
    #[serde(default, rename = "heard_unread")]
    pub unread: usize,
    /// The comment itself, which is saved beside this.
    #[serde(skip)]
    pub comment: Option<SeenRemark>,
}

/// When it got the text that it has now.
pub(super) fn newest(head: &RemarkHead) -> Timestamp {
    head.edited.map_or(head.at, |edited| edited.max(head.at))
}

/// When others could read that text. The comments of a review stay hidden until it is sent, so
/// that can be long after they were written. `None` if GitHub doesn't say when that was: then
/// nobody knows whether the user had read it.
pub(super) fn shown(head: &RemarkHead) -> Option<Timestamp> {
    Some(newest(head).max(head.sent?))
}

pub(super) fn as_seen(head: &RemarkHead) -> SeenRemark {
    SeenRemark {
        id: head.id.clone(),
        edited: head.edited,
    }
}

/// Who may change the repo, as GitHub has said just now.
#[derive(Clone, Default)]
pub(super) struct People {
    me: Option<String>,
    /// `None` if GitHub hasn't told, or if there were too many to ask.
    known: HashMap<String, Option<bool>>,
    pub readers: Readers,
}

impl People {
    pub fn who(&self, person: &Person) -> Answerer {
        if self.me.as_ref() == Some(&person.id) {
            return Answerer::User;
        }
        match self.known.get(&person.id) {
            Some(Some(true)) => Answerer::Writer,
            Some(Some(false)) => Answerer::Reader,
            Some(None) | None => Answerer::Unknown,
        }
    }

    /// The same for a text. If somebody else has changed it, nobody can tell which words are
    /// whose, so it counts no more than the one of them who has less of a say.
    pub fn who_wrote<'a>(&self, text: impl Into<Hands<'a>>) -> Answerer {
        let Hands { author, editor } = text.into();
        let author = self.who(author);
        editor.map_or(author, |editor| author.weaker(self.who(editor)))
    }
}

/// Through whose hands a text went.
pub(super) struct Hands<'a> {
    author: &'a Person,
    editor: Option<&'a Person>,
}

impl<'a> From<&'a RemarkHead> for Hands<'a> {
    fn from(head: &'a RemarkHead) -> Self {
        let editor = head.edited_by.as_ref();
        let author = &head.author;
        Self { author, editor }
    }
}

impl<'a> From<&'a Remark> for Hands<'a> {
    fn from(remark: &'a Remark) -> Self {
        let editor = remark.edited_by.as_ref();
        let author = &remark.author;
        Self { author, editor }
    }
}

/// An answer that an agent doesn't get.
#[derive(Clone)]
pub struct Withheld {
    /// The comment that it is below.
    pub point: Open,
    pub comment: String,
    pub name: String,
    pub text: String,
}

/// The talk without the answers of people who may not change the repo or of whom nobody knows
/// that, and those that were taken out below these comments.
pub(super) fn without_strangers(
    talk: Talk,
    comments: &[RemarkId],
    people: &People,
) -> (Talk, Vec<Withheld>) {
    let counts =
        |answer: &Remark| matches!(people.who_wrote(answer), Answerer::User | Answerer::Writer);
    let known = talk.answers();
    let of_talk = talk.threads.iter().flat_map(|thread| &thread.remarks);
    let told = of_talk.filter(|one| comments.contains(&one.id));
    let withheld = told.flat_map(|comment| {
        let answers = known.to(&comment.id).into_iter();
        let strange = answers.filter(|answer| !counts(answer));
        strange.map(|answer| Withheld {
            point: Open::Remark(comment.id.clone()),
            comment: comment.text.clone(),
            name: match &answer.edited_by {
                Some(editor) => format!("{}, changed by {}", answer.author.name, editor.name),
                None => answer.author.name.clone(),
            },
            text: answer.text.clone(),
        })
    });
    let withheld = withheld.collect();
    let mut threads = talk.threads;
    for thread in &mut threads {
        (thread.remarks).retain(|remark| remark.from_ai || counts(remark));
    }
    (Talk { threads, ..talk }, withheld)
}

impl Words {
    /// Asks GitHub about everybody whose words count for these comments and who isn't in
    /// `known`. An error says nothing about them, but another try may help.
    pub(super) async fn people(
        &self,
        github: &dyn GitHub,
        repo: &str,
        below: &Below<'_>,
        comments: &[RemarkId],
        known: People,
    ) -> Result<People, NotKnown> {
        let readers = self.readers(github, repo, below, comments, known.readers);
        let readers = readers.await?;
        let mut known = known.known;
        let mut others = below.others(comments, &readers);
        others.retain(|person| !known.contains_key(&person.id));
        for (number, person) in others.into_iter().enumerate() {
            let may_write = if number < MOST_PEOPLE {
                match github.may_write(repo, person).await {
                    Ok(may_write) => Some(may_write),
                    Err(PortError::Refused(_)) => None,
                    Err(error) => return Err(error.into()),
                }
            } else {
                None
            };
            known.insert(person.id.clone(), may_write);
        }
        let me = below.me.map(Into::into);
        Ok(People { me, known, readers })
    }
}
