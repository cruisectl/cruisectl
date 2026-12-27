//! Whose answers below the comment of an AI count, and which of them the user has to read.
//!
//! In a public repo, everybody can write below a comment. An agent that is told of "leave it
//! as it is" would believe that, so it only gets the words of the user and of people who may
//! change the repo. Whether a colleague speaks for the comment or against it, no program can
//! tell for sure. So the user decides about it first.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::words::Words;
use crate::domain::work::{Answerer, Open};
use crate::domain::{Person, RemarkHead, RemarkId, Repeat, SeenRemark, Talk, ThreadHead, same_as};
use crate::ports::{GitHub, PortError};

/// So many people hardly ever write below the open comments of one pull request. Each one
/// more takes a request at each look, so the others count as unknown.
const MOST_PEOPLE: usize = 20;

/// What was said about the comments of a pull request, without the texts.
pub(super) struct Below<'a> {
    pub heads: &'a [RemarkHead],
    /// An AI says the same again in a new thread, and what was answered to it still counts.
    pub repeats: &'a [Repeat],
    /// The ID of the user, if it is known.
    pub me: Option<&'a str>,
}

impl<'a> Below<'a> {
    /// The comments that say the same as this one, and itself, each with its thread. A comment
    /// without a thread has no answers.
    fn threads(&self, comment: &RemarkId) -> Vec<(usize, &'a ThreadHead)> {
        let mut same = same_as(self.repeats, comment);
        same.insert(comment);
        let known = self.heads.iter().enumerate();
        let known = known.filter(|(_, head)| same.contains(&head.id));
        let known = known.filter_map(|(at, head)| Some((at, head.thread.as_ref()?)));
        known.collect()
    }

    /// What people have written below this comment of an AI and below those that say the same,
    /// the oldest first.
    fn answers(&self, comment: &RemarkId) -> Vec<&'a RemarkHead> {
        let answers = self.threads(comment).into_iter().flat_map(|(at, thread)| {
            // What a person has written before the comment doesn't answer it.
            let below = self.heads.iter().skip(at + 1);
            let is_in = |head: &&RemarkHead| {
                let its = head.thread.as_ref();
                its.is_some_and(|its| its.id == thread.id) && !head.from_ai
            };
            below.filter(is_in)
        });
        let mut answers: Vec<_> = answers.collect();
        answers.sort_by_key(|head| head.at);
        answers
    }

    /// How many more answers there can be that nobody has read.
    pub fn unread(&self, comment: &RemarkId) -> usize {
        self.threads(comment)
            .iter()
            .map(|(_, thread)| thread.unread)
            .sum()
    }

    /// The comment and its answers, each with its author. `None` if it isn't there.
    pub fn all_of(
        &self,
        comment: &RemarkId,
    ) -> Option<(SeenRemark, Vec<(SeenRemark, &'a Person)>)> {
        let found = self.heads.iter().find(|head| head.id == *comment)?;
        let answers = self.answers(comment).into_iter();
        let answers = answers.map(|head| (as_seen(head), &head.author));
        Some((as_seen(found), answers.collect()))
    }

    fn is_me(&self, person: &Person) -> bool {
        self.me == Some(person.id.as_str())
    }

    /// Those that the user hasn't heard of. What was there before the user has written
    /// something below the comment is known to them. `heard` has what they have read when
    /// they decided about it.
    fn unheard(&self, comment: &RemarkId, heard: &[SeenRemark]) -> Vec<&'a RemarkHead> {
        let mut answers = self.answers(comment);
        let mine = answers.iter().filter(|head| self.is_me(&head.author));
        let last = mine.map(|head| head.at).max();
        let is_new = |head: &RemarkHead| last.is_none_or(|last| newest(head) >= last);
        answers.retain(|head| !self.is_me(&head.author) && is_new(head));
        answers.retain(|head| !heard.contains(&as_seen(head)));
        answers
    }

    /// Everybody but the user who has written below these comments.
    fn others(&self, comments: &[RemarkId]) -> Vec<&'a Person> {
        let mut known = HashSet::new();
        let answers = comments.iter().flat_map(|comment| self.answers(comment));
        let authors = answers.map(|head| &head.author);
        authors
            .filter(|person| !self.is_me(person) && known.insert(person.id.as_str()))
            .collect()
    }

    /// The comments that the user has to decide about, since somebody has answered them who
    /// may have a say in it.
    pub fn asked(
        &self,
        comments: &[RemarkId],
        heard: &HashMap<RemarkId, Heard>,
        people: &People,
    ) -> Vec<RemarkId> {
        let is_asked = |comment: &&RemarkId| {
            let (answers, unread) = heard.get(*comment).map_or((&[][..], 0), |heard| {
                (heard.answers.as_slice(), heard.unread)
            });
            let mut unheard = self.unheard(comment, answers).into_iter();
            // Nobody knows who has written those that nobody has read.
            self.unread(comment) > unread
                || unheard.any(|head| people.who(&head.author) != Answerer::Reader)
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
}

/// When it got the text that it has now.
fn newest(head: &RemarkHead) -> Timestamp {
    head.edited.map_or(head.at, |edited| edited.max(head.at))
}

fn as_seen(head: &RemarkHead) -> SeenRemark {
    SeenRemark {
        id: head.id.clone(),
        edited: head.edited,
    }
}

/// Who may change the repo, as GitHub has said just now.
#[derive(Default)]
pub(super) struct People {
    me: Option<String>,
    known: HashMap<String, bool>,
}

impl People {
    pub fn who(&self, person: &Person) -> Answerer {
        if self.me.as_ref() == Some(&person.id) {
            return Answerer::User;
        }
        match self.known.get(&person.id) {
            Some(true) => Answerer::Writer,
            Some(false) => Answerer::Reader,
            None => Answerer::Unknown,
        }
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
    let counts = |person: &Person| matches!(people.who(person), Answerer::User | Answerer::Writer);
    let of_talk = talk.threads.iter().flat_map(|thread| &thread.remarks);
    let told = of_talk.filter(|one| comments.contains(&one.id));
    let withheld = told.flat_map(|comment| {
        let answers = talk.answers_to(&comment.id).into_iter();
        let strange = answers.filter(|answer| !counts(&answer.author));
        strange.map(|answer| Withheld {
            point: Open::Remark(comment.id.clone()),
            comment: comment.text.clone(),
            name: answer.author.name.clone(),
            text: answer.text.clone(),
        })
    });
    let withheld = withheld.collect();
    let mut threads = talk.threads;
    for thread in &mut threads {
        (thread.remarks).retain(|remark| remark.from_ai || counts(&remark.author));
    }
    (Talk { threads, ..talk }, withheld)
}

impl Words {
    /// Asks GitHub about everybody who has written below these comments. An error says nothing
    /// about them, but another try may help.
    pub(super) async fn people(
        &self,
        github: &dyn GitHub,
        repo: &str,
        below: &Below<'_>,
        comments: &[RemarkId],
    ) -> Result<People, PortError> {
        let mut known = HashMap::new();
        for person in below.others(comments).into_iter().take(MOST_PEOPLE) {
            match github.may_write(repo, person).await {
                Ok(may_write) => {
                    known.insert(person.id.clone(), may_write);
                }
                Err(PortError::Refused(_)) => {}
                Err(error) => return Err(error),
            }
        }
        let me = below.me.map(Into::into);
        Ok(People { me, known })
    }
}
