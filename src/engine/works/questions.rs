//! What the user has to read before they decide about the comment of an AI that a colleague
//! has answered.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::deeds::github_failed;
use super::findings::Findings;
use super::outside::Failure;
use super::people::{Below, Heard, People};
use super::review::place_of;
use super::words::Words;
use crate::clean::{clean, clean_lines};
use crate::domain::review::{About, AiFinding, FindingState, LONGEST_WORDS, Place, Said, Weight};
use crate::domain::work::{
    Answerer, AskedPoint, FindingId, Hold, Need, Open, PersonsAnswer, PersonsAnswers, Work,
};
use crate::domain::{Remark, RemarkId, SeenRemark, Sha, Talk};
use crate::ports::GitHub;
use crate::store::SavedWork;

/// The newest ones say how it stands.
const MOST_ANSWERS: usize = 10;

const CHANGED: &str = "The comments on GitHub have changed just now";

pub(super) type Questions = BTreeMap<RemarkId, Question>;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Question {
    /// The comment as the user can read it.
    pub seen: SeenRemark,
    words: Option<Said>,
    place: Option<Place>,
    /// All of them, also those that aren't shown.
    heard: Vec<(SeenRemark, Answerer)>,
    answers: PersonsAnswers,
}

impl Question {
    /// `None` if the comment isn't in there.
    fn new(id: &RemarkId, talk: &Talk, words: &Words, people: &People) -> Option<Self> {
        let mut threads = talk.threads.iter();
        let (thread, comment) = threads.find_map(|thread| {
            let comment = thread.remarks.iter().find(|one| one.id == *id)?;
            Some((thread, comment))
        })?;
        let answers = talk.answers_to(id);
        let of = |answer: &&Remark| (answer.as_seen(), people.who(&answer.author));
        Some(Self {
            seen: comment.as_seen(),
            words: Said::of(&words.hidden.redact(&comment.text)),
            place: place_of(thread, &words.hidden),
            heard: answers.iter().map(of).collect(),
            answers: PersonsAnswers {
                unread: talk.unread_answers_to(id),
                ..shown(answers, words, people)
            },
        })
    }

    pub fn heard(&self) -> Heard {
        let answers = self.heard.iter().map(|(seen, _)| seen.clone());
        Heard {
            answers: answers.collect(),
            unread: self.answers.unread,
        }
    }

    /// Whether this is still all that GitHub has.
    fn is_new_enough(&self, comment: &RemarkId, below: &Below<'_>, people: &People) -> bool {
        let Some((seen, answers)) = below.all_of(comment) else {
            return false;
        };
        let answers = answers.into_iter();
        let heard = answers.map(|(seen, person)| (seen, people.who(person)));
        self.seen == seen
            && self.answers.unread == below.unread(comment)
            && heard.eq(self.heard.iter().cloned())
    }

    /// Adds to a point what the reviewer doesn't know. `finding` is the ID of the comment as
    /// one.
    pub fn add_to(&self, asked: &mut AskedPoint, finding: FindingId) {
        asked.answers.clone_from(&self.answers);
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

/// If there isn't room for all, those of people who have a say in it come first. In a public
/// repo, others could push them out.
fn shown(answers: Vec<&Remark>, words: &Words, people: &People) -> PersonsAnswers {
    let rank = |answer: &Remark| match people.who(&answer.author) {
        // An agent doesn't get one without words, so it takes no room from the others.
        Answerer::User | Answerer::Writer if answer.has_words() => 0,
        Answerer::User | Answerer::Writer => 1,
        Answerer::Unknown => 2,
        Answerer::Reader => 3,
    };
    // Two of the same second stay as they are on GitHub.
    let mut answers: Vec<(usize, &Remark)> = answers.into_iter().enumerate().collect();
    answers.sort_by_key(|(number, answer)| (rank(answer), Reverse(*number)));
    let left_out = answers.split_off(answers.len().min(MOST_ANSWERS));
    answers.sort_by_key(|(number, _)| *number);
    let has_say = |(_, answer): &&(usize, &Remark)| people.who(&answer.author) != Answerer::Reader;
    let shown = answers.into_iter().map(|(_, answer)| PersonsAnswer {
        name: clean(&answer.author.name),
        who: people.who(&answer.author),
        text: cut(&clean_lines(&words.hidden.redact(&answer.text))),
    });
    PersonsAnswers {
        shown: shown.collect(),
        more: left_out.len(),
        more_with_say: left_out.iter().filter(has_say).count(),
        unread: 0,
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
    /// The questions about these comments. What is known already isn't read again, and
    /// `known` is what GitHub has shown for that.
    pub(super) async fn questions(
        &self,
        github: &dyn GitHub,
        saved: &SavedWork,
        findings: &Findings,
        comments: &[RemarkId],
        known: (&Below<'_>, &People),
    ) -> Result<Questions, Failure> {
        let (work, old, (below, people)) = (&saved.work, findings.questions(), known);
        // The words that the user reads stay the same until they have answered, or a new answer
        // of a colleague would count as read. That they are gone would leave a question that
        // nobody can answer.
        let is_asked = |id: &&RemarkId| is_asked_now(work, id);
        let kept = old.iter().filter(|(id, _)| is_asked(id));
        let mut questions: Questions = kept.map(|(id, old)| (id.clone(), old.clone())).collect();
        // The same if the agents disagree about it: the page is there without the answer, so
        // the user is asked about that once they have decided.
        let is_on_page = |id: &&RemarkId| {
            let is_it = |point: &Open| matches!(point, Open::Remark(other) if other == *id);
            is_asked(id) && work.rejected.iter().any(|old| is_it(&old.point))
        };
        let mut new = Vec::new();
        for comment in comments {
            if questions.contains_key(comment) || is_on_page(&comment) {
                continue;
            }
            let old = old.get(comment);
            match old.filter(|old| old.is_new_enough(comment, below, people)) {
                Some(old) => {
                    questions.insert(comment.clone(), old.clone());
                }
                None => new.push(comment.clone()),
            }
        }
        if let Some(pr) = work.pr.as_ref().filter(|_| !new.is_empty()) {
            // All of a question is from this one look, so nothing counts as read that isn't
            // shown.
            let talk = self.talk(pr).await;
            let talk = talk.map_err(|error| github_failed(&error))?;
            let now = Below {
                heads: &talk.heads(),
                repeats: &talk.repeats(),
                me: below.me,
            };
            let people = self.people(github, &work.repo, &now, &new).await;
            let people = people.map_err(|error| github_failed(&error))?;
            let asked = now.asked(&new, findings.heard(), &people);
            for comment in new {
                let question = Question::new(&comment, &talk, self, &people);
                let question = question.filter(|_| asked.contains(&comment));
                let question = question.ok_or_else(|| Failure {
                    why: CHANGED.into(),
                    again: true,
                })?;
                questions.insert(comment, question);
            }
        }
        Ok(questions)
    }
}
