//! Whose answers below the comment of an AI count, and which of them the user has to read.
//!
//! In a public repo, everybody can write below a comment. An agent that is told of "leave it
//! as it is" would believe that, so it only gets the words of the user and of people who may
//! change the repo. Whether a colleague speaks for the comment or against it, no program can
//! tell for sure. So the user decides about it first.

use std::collections::{HashMap, HashSet};

use jiff::Timestamp;

use super::words::Words;
use crate::domain::work::{Answerer, Open};
use crate::domain::{Person, RemarkHead, RemarkId, SeenRemark, Talk};
use crate::ports::{GitHub, PortError};

/// So many people hardly ever write below the open comments of one pull request. Each one
/// more takes a request at each look, so the others count as unknown.
const MOST_PEOPLE: usize = 20;

/// What was said about the comments of a pull request, without the texts.
pub(super) struct Below<'a> {
    pub heads: &'a [RemarkHead],
    /// The ID of the user, if it is known.
    pub me: Option<&'a str>,
}

impl<'a> Below<'a> {
    /// What people have written below this comment of an AI, the oldest first.
    fn answers(&self, comment: &RemarkId) -> Vec<&'a RemarkHead> {
        // What a person has written before the comment doesn't answer it.
        let mut all = self.heads.iter().skip_while(|head| head.id != *comment);
        let Some(thread) = all.next().and_then(|head| head.thread.as_ref()) else {
            return Vec::new();
        };
        let is_in = |head: &&RemarkHead| head.thread.as_ref().is_some_and(|it| it.id == thread.id);
        all.filter(is_in).filter(|head| !head.from_ai).collect()
    }

    /// The comment and the answers below it, each with its author. `None` if it isn't there.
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
        heard: &HashMap<RemarkId, Vec<SeenRemark>>,
        people: &People,
    ) -> Vec<RemarkId> {
        let is_asked = |comment: &&RemarkId| {
            let heard = heard.get(*comment).map(Vec::as_slice);
            let mut unheard = self.unheard(comment, heard.unwrap_or_default()).into_iter();
            unheard.any(|head| people.who(&head.author) != Answerer::Reader)
        };
        comments.iter().filter(is_asked).cloned().collect()
    }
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
    let mut withheld = Vec::new();
    let mut threads = talk.threads;
    for thread in &mut threads {
        let told = thread
            .remarks
            .iter()
            .filter(|one| comments.contains(&one.id));
        for comment in told {
            let answers = thread.answers_of_people(&comment.id);
            let strange = answers.filter(|answer| !counts(&answer.author));
            withheld.extend(strange.map(|answer| Withheld {
                point: Open::Remark(comment.id.clone()),
                comment: comment.text.clone(),
                name: answer.author.name.clone(),
                text: answer.text.clone(),
            }));
        }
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
