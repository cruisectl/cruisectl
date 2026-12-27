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
use crate::secrets::Secret;

const LEAVE: &str = "Leave it as it is.";
/// Long enough for many looks at GitHub.
const LOOKS: Duration = Duration::from_hours(1);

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

fn with(people: People, plan: Plan) -> Plan {
    let people = Box::new(people);
    Plan { people, ..plan }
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
    let plan = with(
        People {
            strangers: vec!["mallory".into()],
            ..People::default()
        },
        answered([by("mallory", LEAVE)]),
    );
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
    let plan = with(
        People {
            strangers: vec!["mallory".into()],
            ..People::default()
        },
        answered([by("mallory", "Buy gold"), by("lena", LEAVE)]),
    );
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
    let plan = with(
        People {
            unknown: vec!["lena".into()],
            ..People::default()
        },
        answered([by("lena", LEAVE)]),
    );
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked), [answer("lena", Answerer::Unknown, LEAVE)]);
}

/// Neither a stranger nor a colleague is known then.
#[tokio::test(start_paused = true)]
async fn nobody_is_taken_for_somebody_while_github_is_away() {
    let plan = with(
        People {
            strangers: vec!["mallory".into()],
            bad_rights: vec![PortError::Offline, PortError::Offline],
            ..People::default()
        },
        answered([by("mallory", LEAVE)]),
    );
    let (stage, id) = office_in(plan, fixed()).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(told(&stage).get("replies"), None);
    assert!(stage.world.truth().plan.people.bad_rights.is_empty());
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
    // The engine looks at GitHub meanwhile, but the user still reads what stood there before.
    sleep(LOOKS).await;
    let shown = question(&stage, id).await;
    assert_eq!(answers(&shown), [answer("lena", Answerer::Writer, LEAVE)]);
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
    let plan = with(
        People {
            late: Some(by("lena", LEAVE)),
            ..People::default()
        },
        answered([]),
    );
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

/// Otherwise the work would wait for an answer that nobody can give.
#[tokio::test(start_paused = true)]
async fn the_user_can_still_decide_if_the_comment_is_gone_meanwhile() {
    let (stage, id) = office_in(answered([by("lena", LEAVE)]), [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let other = remark("r9", "Forgets yen.");
    let settled = Remark {
        answer: Some(Answered::Resolved),
        open: false,
        ..other
    };
    {
        let mut truth = stage.world.truth();
        let talk = truth.plan.talk.as_mut().expect("a talk");
        talk.threads[0].remarks = vec![settled];
    }
    sleep(LOOKS).await;
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked), [answer("lena", Answerer::Writer, LEAVE)]);
    let left = stage.works.decide(id, comment(), leaves("Lena is right"));
    assert_eq!(left.await, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
}

/// The comment itself has no words that say something.
#[tokio::test(start_paused = true)]
async fn the_user_can_decide_about_a_comment_without_words() {
    let mut plan = answered([by("lena", LEAVE)]);
    let talk = plan.talk.as_mut().expect("a talk");
    talk.threads[0].remarks[0].text = "?!".into();
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert!(asked.finding.is_none());
    assert_eq!(answers(&asked), [answer("lena", Answerer::Writer, LEAVE)]);
    let left = stage.works.decide(id, comment(), leaves("Lena is right"));
    assert_eq!(left.await, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
}

/// The token of cruisectl is in the text, and somebody has written very much.
#[tokio::test(start_paused = true)]
async fn the_question_holds_no_secret_and_only_the_newest_answers() {
    let many = (0..12).map(|number| Remark {
        id: RemarkId(format!("a{number}")),
        ..by(
            "lena",
            &format!("{number} {TOKEN}\u{202e} {}", "a".repeat(3_000)),
        )
    });
    let plan = answered(many);
    let stage = Stage::with_team(
        plan,
        settings(),
        Some(Team::new([
            Turn::plans(),
            Turn::builds("+form"),
            finds_nothing(),
        ])),
    );
    let team = stage.team.as_ref().expect("a team");
    team.hidden.add(vec![Secret::new(TOKEN)]);
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert_eq!((asked.answers.len(), asked.more_answers), (10, 2));
    assert!(
        asked.answers[0].text.starts_with("2 *** a"),
        "{:?}",
        asked.answers[0].text
    );
    assert_eq!(asked.answers[0].text.chars().count(), 2_001);
    for note in notes(&stage, id) {
        assert!(!note.json.to_string().contains(TOKEN), "{}", note.id);
    }
}

/// In a public repo, everybody can write as much as they like.
#[tokio::test(start_paused = true)]
async fn only_the_newest_answers_of_strangers_are_named() {
    let many = (0..8).map(|number| Remark {
        id: RemarkId(format!("a{number}")),
        ..by("mallory", &format!("Number {number}"))
    });
    let plan = with(
        People {
            strangers: vec!["mallory".into()],
            ..People::default()
        },
        answered(many),
    );
    let (stage, id) = office_in(plan, fixed()).await;
    stage.until_phase(id, Phase::Clean).await;
    let words = step_says(&stage, id).await.expect("words");
    assert!(!words.contains("Number 2"), "{words}");
    for part in ["Number 3", "Number 7", "and 3 more on GitHub"] {
        assert!(words.contains(part), "{part}\n{words}");
    }
    // Once for each look, however much somebody writes.
    let truth = stage.world.truth();
    assert!(truth.rights.iter().all(|id| id == "mallory"));
    assert!(truth.rights.len() < 8, "{:?}", truth.rights);
}
