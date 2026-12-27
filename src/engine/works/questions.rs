//! What the user has to read before they decide about the comment of an AI that a colleague
//! has answered.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::deeds::github_failed;
use super::outside::Failure;
use super::people::{Below, People};
use super::review::place_of;
use super::words::Words;
use crate::clean::{clean, clean_lines};
use crate::domain::review::{About, AiFinding, FindingState, LONGEST_WORDS, Place, Said, Weight};
use crate::domain::work::{Answerer, AskedPoint, FindingId, Hold, Need, Open, PersonsAnswer, Work};
use crate::domain::{RemarkId, SeenRemark, Sha, Talk, Thread};

/// The newest ones say how it stands.
const MOST_ANSWERS: usize = 10;

pub(super) type Questions = BTreeMap<RemarkId, Question>;

/// Which answers there are, and from whom.
type Heard = Vec<(SeenRemark, Answerer)>;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Question {
    /// The comment as the user can read it.
    pub seen: SeenRemark,
    /// Otherwise GitHub hasn't shown the comment with this text, and the rest is missing.
    is_read: bool,
    words: Option<Said>,
    place: Option<Place>,
    /// All of them, also those that aren't shown.
    heard: Heard,
    answers: Vec<PersonsAnswer>,
    more_answers: usize,
}

impl Question {
    /// If `talk` doesn't have the comment with this text, it is read once more at the next look.
    fn new(seen: SeenRemark, heard: Heard, talk: &Talk, words: &Words, people: &People) -> Self {
        let mut threads = talk.threads.iter();
        let found = threads.find_map(|thread: &Thread| {
            let mut remarks = thread.remarks.iter();
            let comment = remarks.find(|one| one.as_seen() == seen)?;
            Some((thread, comment))
        });
        let mut question = Self {
            seen,
            is_read: found.is_some(),
            words: None,
            place: None,
            heard,
            answers: Vec::new(),
            more_answers: 0,
        };
        let Some((thread, comment)) = found else {
            return question;
        };
        question.words = Said::of(&words.hidden.redact(&comment.text));
        question.place = place_of(thread, &words.hidden);
        let answers = thread.answers_of_people(&comment.id);
        let answers = answers.map(|answer| PersonsAnswer {
            name: clean(&answer.author.name),
            who: people.who(&answer.author),
            text: cut(&clean_lines(&words.hidden.redact(&answer.text))),
        });
        question.answers = answers.collect();
        question.more_answers = question.answers.len().saturating_sub(MOST_ANSWERS);
        question.answers.drain(..question.more_answers);
        question
    }

    pub fn heard(&self) -> Vec<SeenRemark> {
        self.heard.iter().map(|(seen, _)| seen.clone()).collect()
    }

    /// Adds to a point what the reviewer doesn't know. `finding` is the ID of the comment as
    /// one.
    pub fn add_to(&self, asked: &mut AskedPoint, finding: FindingId) {
        asked.answers.clone_from(&self.answers);
        asked.more_answers = self.more_answers;
        if asked.finding.is_some() {
            return;
        }
        let words = self.words.clone();
        asked.finding = words.map(|words| AiFinding {
            id: finding,
            about: About::Code,
            criterion: None,
            place: self.place.clone(),
            words,
            weight: Weight::High,
            state: FindingState::Open,
            decision: None,
            seen: Sha(String::new()),
            more: None,
        });
    }
}

fn cut(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(LONGEST_WORDS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

/// Whether the user is asked about this comment right now.
fn is_asked_now(work: &Work, comment: &RemarkId) -> bool {
    let is_it = |point: &Open| matches!(point, Open::Remark(id) if id == comment);
    matches!(&work.hold, Some(Hold::Needs(Need::Disputed(open))) if open.iter().any(is_it))
}

impl Words {
    /// The questions about these comments. What is known already isn't read again.
    pub(super) async fn questions(
        &self,
        work: &Work,
        old: &Questions,
        comments: &[RemarkId],
        below: &Below<'_>,
        people: &People,
    ) -> Result<Questions, Failure> {
        // The words that the user reads stay the same until they have answered, or a new answer
        // of a colleague would count as read. That they are gone would leave a question that
        // nobody can answer.
        let is_asked_now = |id: &&RemarkId| is_asked_now(work, id);
        let kept = old.iter().filter(|(id, _)| is_asked_now(id));
        let mut questions: Questions = kept.map(|(id, old)| (id.clone(), old.clone())).collect();
        let mut new = HashMap::new();
        for comment in comments {
            if questions.get(comment).is_some_and(|kept| kept.is_read) {
                continue;
            }
            let Some((seen, answers)) = below.all_of(comment) else {
                continue;
            };
            let heard = answers.iter();
            let heard: Heard = heard
                .map(|(seen, person)| (seen.clone(), people.who(person)))
                .collect();
            let known = old
                .get(comment)
                .filter(|old| old.seen == seen && old.heard == heard && old.is_read);
            match known {
                Some(known) => {
                    questions.insert(comment.clone(), known.clone());
                }
                None => {
                    new.insert(comment, (seen, heard));
                }
            }
        }
        if let Some(pr) = work.pr.as_ref().filter(|_| !new.is_empty()) {
            let talk = self.talk(pr).await;
            let talk = talk.map_err(|error| github_failed(&error))?;
            for (comment, (seen, heard)) in new {
                let question = Question::new(seen, heard, &talk, self, people);
                questions.insert(comment.clone(), question);
            }
        }
        Ok(questions)
    }
}
