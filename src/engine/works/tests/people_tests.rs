//! Whose answers below a comment of an AI count. Everybody can write below a comment in a
//! public repo.

use serde_json::{Value, json};

use super::answer_tests::{said, until_asked};
use super::fix_tests::*;
use super::review_tests::*;
use super::*;
use crate::domain::review::Decision;
use crate::domain::work::{Answerer, PersonsAnswer};
use crate::domain::{Answered, Remark};

const LEAVE: &str = "Leave it as it is.";

fn by(who: &str, text: &str) -> Remark {
    Remark {
        author: Person {
            id: who.into(),
            name: who.into(),
        },
        from_ai: false,
        ..remark(&format!("of-{who}"), text)
    }
}

fn answered(answers: impl IntoIterator<Item = Remark>) -> Plan {
    let mut plan = remarked("Rounds down.");
    let talk = plan.talk.as_mut().expect("a talk");
    talk.threads[0].remarks.extend(answers);
    plan
}

fn fixed() -> [Turn; 3] {
    [finds_nothing(), Turn::fixes("+up"), says("gone")]
}

/// What the agent is told of the first comment.
fn told(stage: &Stage) -> Value {
    fix(stage).data["comments"][0].clone()
}

/// What the step with the fix has to tell the user.
async fn step_says(stage: &Stage, id: WorkId) -> Option<String> {
    let steps = stage.works.page(id).await.expect("a page").steps;
    let mut fixes = steps.into_iter().filter(|past| past.step == Step::Fix);
    match fixes.next().expect("a fix").end.expect("an end").how {
        HowEnded::Found(words) => Some(words),
        _ => None,
    }
}

/// The only point that the user is asked about.
async fn question(stage: &Stage, id: WorkId) -> AskedPoint {
    let asked = stage.works.page(id).await.expect("a page").to_settle;
    match asked.expect("a question").what {
        Unsettled::Disputed(mut dispute) if dispute.points.len() == 1 => dispute.points.remove(0),
        _ => panic!("another question"),
    }
}

fn answers(asked: &AskedPoint) -> Vec<(String, Answerer, String)> {
    let of = |one: &PersonsAnswer| (one.name.clone(), one.who, one.text.clone());
    asked.answers.iter().map(of).collect()
}

fn answer(name: &str, who: Answerer, text: &str) -> (String, Answerer, String) {
    (name.into(), who, text.into())
}

#[tokio::test(start_paused = true)]
async fn what_a_stranger_answers_never_reaches_the_agent() {
    let plan = Plan {
        strangers: vec!["mallory".into()],
        ..answered([by("mallory", LEAVE)])
    };
    let (stage, id) = office_in(plan, fixed()).await;
    stage.until_phase(id, Phase::Clean).await;

    assert_eq!(told(&stage)["text"], "Rounds down.");
    for job in jobs(&stage) {
        let data = job.data.to_string();
        assert!(!data.contains("Leave it"), "{data}");
    }
    let words = step_says(&stage, id).await.expect("words");
    let both = "\"Rounds down.\", answered by \"mallory\" with \"Leave it as it is.\"";
    assert!(words.contains(both), "{words}");
}

#[tokio::test(start_paused = true)]
async fn the_agent_hears_what_the_user_has_answered() {
    let (stage, id) = office_in(answered([by(ME, "Use up.")]), fixed()).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(told(&stage)["replies"], json!(["Use up."]));
    assert_eq!(stage.world.truth().rights, Vec::<String>::new());
}

/// It can speak for the comment or against it, and no program can tell for sure.
#[tokio::test(start_paused = true)]
async fn the_user_decides_once_a_colleague_has_answered() {
    let plan = Plan {
        strangers: vec!["mallory".into()],
        ..answered([by("mallory", "Buy gold"), by("lena", LEAVE)])
    };
    let (stage, id) = office_in(plan, fixed()).await;
    until_asked(&stage, id).await;
    assert_eq!(jobs(&stage).len(), 3, "an agent was started for it");

    let asked = question(&stage, id).await;
    let finding = asked.finding.as_ref().expect("the comment");
    assert_eq!(finding.words.as_str(), "Rounds down.");
    assert_eq!(
        answers(&asked),
        [
            answer("mallory", Answerer::Reader, "Buy gold"),
            answer("lena", Answerer::Writer, LEAVE),
        ]
    );

    let wants = stage.works.decide(id, comment(), Decision::Wants).await;
    assert_eq!(wants, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    let told = told(&stage);
    assert_eq!(told["user_wants"], true);
    assert_eq!(told["replies"], json!([LEAVE]));
}

#[tokio::test(start_paused = true)]
async fn the_user_can_leave_a_comment_that_a_colleague_has_answered() {
    let (stage, id) = office_in(answered([by("lena", LEAVE)]), [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let left = stage.works.decide(id, comment(), leaves("Lena is right"));
    assert_eq!(left.await, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    let expected = Answered::Rejected("Lena is right".into());
    assert_eq!(said(&stage), Some((expected, false)));
}

#[tokio::test(start_paused = true)]
async fn if_github_does_not_tell_who_may_write_the_user_decides() {
    let plan = Plan {
        unknown: vec!["lena".into()],
        ..answered([by("lena", LEAVE)])
    };
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked), [answer("lena", Answerer::Unknown, LEAVE)]);
}

/// Neither a stranger nor a colleague is known then.
#[tokio::test(start_paused = true)]
async fn nobody_is_taken_for_somebody_while_github_is_away() {
    let plan = Plan {
        strangers: vec!["mallory".into()],
        bad_rights: vec![PortError::Offline, PortError::Offline],
        ..answered([by("mallory", LEAVE)])
    };
    let (stage, id) = office_in(plan, fixed()).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(told(&stage).get("replies"), None);
    assert!(stage.world.truth().plan.bad_rights.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_was_changed_since_is_asked_about_again() {
    let (stage, id) = office_in(answered([by("lena", LEAVE)]), fixed()).await;
    until_asked(&stage, id).await;
    {
        let mut truth = stage.world.truth();
        let talk = truth.plan.talk.as_mut().expect("a talk");
        let answer = &mut talk.threads[0].remarks[1];
        answer.text = "Do change it.".into();
        answer.edited = Some(fixtures::at(5));
    }
    let wants = stage.works.decide(id, comment(), Decision::Wants).await;
    assert_eq!(wants, Ok(()));
    let is_new = |state: &WorkState| state.saved.work.hold.is_none();
    stage.until(id, "the next look", is_new).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert_eq!(
        answers(&asked),
        [answer("lena", Answerer::Writer, "Do change it.")]
    );
}

/// The last look at the pull request knew nothing of it.
#[tokio::test(start_paused = true)]
async fn an_answer_that_comes_right_before_the_agent_starts_is_asked_about() {
    let plan = Plan {
        late: Some(by("lena", LEAVE)),
        ..answered([])
    };
    let (stage, id) = office_in(plan, fixed()).await;
    until_asked(&stage, id).await;
    assert_eq!(jobs(&stage).len(), 3, "an agent was started for it");
}

#[tokio::test(start_paused = true)]
async fn the_last_word_of_the_user_counts_more_than_that_of_a_colleague() {
    let mine = Remark {
        at: fixtures::at(2),
        ..by(ME, "Use up.")
    };
    let plan = answered([by("lena", LEAVE), mine]);
    let (stage, id) = office_in(plan, fixed()).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(told(&stage)["replies"], json!([LEAVE, "Use up."]));
}

/// Otherwise the comment would be settled before anybody has read the answer.
#[tokio::test(start_paused = true)]
async fn a_rejection_is_not_saved_if_a_colleague_has_answered_meanwhile() {
    let turns = [finds_nothing(), rejects(WHY), says("gone")];
    let (stage, id) = office_in(answered([]), turns).await;
    let is_told = |_: &WorkState| jobs(&stage).len() == 4;
    stage.until(id, "the fix", is_told).await;
    {
        let mut truth = stage.world.truth();
        let talk = truth.plan.talk.as_mut().expect("a talk");
        talk.threads[0].remarks.push(by("lena", "Please fix it."));
    }
    until_asked(&stage, id).await;
    assert_eq!(said(&stage), None);
    let asked = question(&stage, id).await;
    assert_eq!(asked.reason.as_deref(), Some(WHY));
    assert_eq!(
        answers(&asked),
        [answer("lena", Answerer::Writer, "Please fix it.")]
    );
}
