//! Whose answers below a comment of an AI count. Everybody can write below a comment in a
//! public repo.

use serde_json::{Value, json};

use super::super::people::{self, Below};
use super::super::questions::Questions;
use super::answer_tests::{fixed_in, pushed, said, until_asked};
use super::fix_tests::*;
use super::review_tests::*;
use super::*;
use crate::domain::review::Decision;
use crate::domain::work::{Answerer, PersonsAnswer};
use crate::domain::{Answered, Remark};
use crate::secrets::Secret;

const LEAVE: &str = "Leave it as it is.";
/// Long enough for many looks at GitHub.
const LOOKS: Duration = Duration::from_secs(60 * 60);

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

/// [`TOKEN`] is a secret of cruisectl here.
async fn office_with_secret(plan: Plan, turns: impl IntoIterator<Item = Turn>) -> (Stage, WorkId) {
    let first = [Turn::plans(), Turn::builds("+form")];
    let team = Team::new(first.into_iter().chain(turns));
    team.hidden.add(vec![Secret::new(TOKEN)]);
    let stage = Stage::with_team(plan, settings(), Some(team));
    stage.start().await;
    let id = stage.works.add(new_work(1)).await.expect("add");
    (stage, id)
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
    let notes = notes(&stage, id);
    let asked = notes.iter().find(|note| note.id == "asked");
    assert_eq!(asked.expect("the questions").json, json!({}));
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
    let (stage, id) = office_in(plan, fixed()).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked), [answer("lena", Answerer::Unknown, LEAVE)]);

    let wants = stage.works.decide(id, comment(), Decision::Wants).await;
    assert_eq!(wants, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(told(&stage).get("replies"), None);
    let words = step_says(&stage, id).await.expect("words");
    assert!(words.contains("answered by \"lena\""), "{words}");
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
    let finding = asked.finding.as_ref().expect("the comment");
    assert_eq!(finding.seen, only_finding(&stage, id).seen);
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
            "lena\u{202e}",
            &format!("{number} {TOKEN}\u{202e} {}", "a".repeat(3_000)),
        )
    });
    let mut plan = answered(many);
    let talk = plan.talk.as_mut().expect("a talk");
    talk.threads[0].remarks[0].text = format!("Shows {TOKEN}.");
    let (stage, id) = office_with_secret(plan, [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert_eq!((asked.answers.len(), asked.more_answers), (10, 2));
    let finding = asked.finding.as_ref().expect("the comment");
    assert_eq!(finding.words.as_str(), "Shows ***.");
    assert!(
        asked.answers[0].text.starts_with("2 *** a"),
        "{:?}",
        asked.answers[0].text
    );
    assert_eq!(asked.answers[0].text.chars().count(), 2_001);
    for note in notes(&stage, id) {
        let note = note.json.to_string();
        assert!(
            !note.contains(TOKEN) && !note.contains('\u{202e}'),
            "{note}"
        );
    }
}

/// Somebody can have changed the database.
#[tokio::test(start_paused = true)]
async fn a_damaged_question_is_cleaned_before_it_is_shown() {
    let (stage, id) = office_in(answered([by("lena", LEAVE)]), [finds_nothing()]).await;
    until_asked(&stage, id).await;
    for part in ["lena", "Leave"] {
        stage.damage(&format!(
            "UPDATE findings SET json = replace(json, '{part}', '{part}' || char(8238)) \
             WHERE id = 'asked'"
        ));
    }
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked), [answer("lena", Answerer::Writer, LEAVE)]);
}

/// In a public repo, everybody can write as much as they like.
#[tokio::test(start_paused = true)]
async fn only_the_newest_answers_of_strangers_are_named() {
    let many = (0..8).map(|number| Remark {
        id: RemarkId(format!("a{number}")),
        ..by("mallory", &format!("Number {number} {TOKEN}"))
    });
    let plan = with(
        People {
            strangers: vec!["mallory".into()],
            ..People::default()
        },
        answered(many),
    );
    let (stage, id) = office_with_secret(plan, fixed()).await;
    stage.until_phase(id, Phase::Clean).await;
    let words = step_says(&stage, id).await.expect("words");
    assert!(
        !words.contains("Number 2") && !words.contains(TOKEN),
        "{words}"
    );
    for part in ["Number 3", "Number 7", "and 3 more on GitHub"] {
        assert!(words.contains(part), "{part}\n{words}");
    }
    // Once for each look, however much somebody writes.
    let truth = stage.world.truth();
    assert!(truth.rights.iter().all(|id| id == "mallory"));
    assert!(truth.rights.len() < 8, "{:?}", truth.rights);
}

/// Each one more would take a request at each look.
#[tokio::test(start_paused = true)]
async fn the_user_decides_if_very_many_people_have_answered() {
    let names: Vec<String> = (0..21).map(|number| format!("m{number}")).collect();
    let plan = with(
        People {
            strangers: names.clone(),
            ..People::default()
        },
        answered(names.iter().map(|name| by(name, LEAVE))),
    );
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    let last = answers(&asked).pop();
    assert_eq!(last, Some(answer("m20", Answerer::Unknown, LEAVE)));
    assert!(!stage.world.truth().rights.contains(&"m20".into()));
}

/// The user has not read these words when they wrote their own.
#[tokio::test(start_paused = true)]
async fn an_answer_that_was_changed_after_that_of_the_user_is_asked_about() {
    let changed = Remark {
        edited: Some(fixtures::at(5)),
        ..by("lena", LEAVE)
    };
    let mine = Remark {
        at: fixtures::at(2),
        ..by(ME, "Use up.")
    };
    let (stage, id) = office_in(answered([changed, mine]), [finds_nothing()]).await;
    until_asked(&stage, id).await;
}

#[tokio::test(start_paused = true)]
async fn what_stood_there_before_the_comment_is_no_answer_to_it() {
    let mut plan = answered([]);
    let talk = plan.talk.as_mut().expect("a talk");
    talk.threads[0]
        .remarks
        .insert(0, by("lena", "Is this right?"));
    let (stage, id) = office_in(plan, fixed()).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(told(&stage)["text"], "Rounds down.");
}

/// The reviewer has seen that it is fixed, so nothing is left to decide.
#[tokio::test(start_paused = true)]
async fn a_fix_counts_although_a_colleague_has_answered_meanwhile() {
    let (stage, id) = office_in(answered([]), fixed()).await;
    let is_told = |_: &WorkState| jobs(&stage).len() == 4;
    stage.until(id, "the fix", is_told).await;
    {
        let mut truth = stage.world.truth();
        let talk = truth.plan.talk.as_mut().expect("a talk");
        talk.threads[0].remarks.push(by("lena", "Please fix it."));
    }
    stage.until_phase(id, Phase::Clean).await;
    let expected = fixed_in(pushed(&stage, id));
    assert_eq!(said(&stage), Some((expected, true)));
}

/// The user reads the words that the comment has now.
#[tokio::test(start_paused = true)]
async fn a_comment_that_was_changed_since_is_asked_about_with_its_new_words() {
    let (stage, id) = office_in(answered([by("lena", LEAVE)]), [finds_nothing()]).await;
    until_asked(&stage, id).await;
    {
        let mut truth = stage.world.truth();
        let talk = truth.plan.talk.as_mut().expect("a talk");
        let comment = &mut talk.threads[0].remarks[0];
        comment.text = "Rounds up.".into();
        comment.edited = Some(fixtures::at(5));
    }
    let left = stage.works.decide(id, comment(), leaves("Lena is right"));
    assert_eq!(left.await, Ok(()));
    let is_new = |state: &WorkState| state.saved.work.hold.is_none();
    stage.until(id, "the next look", is_new).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    let finding = asked.finding.as_ref().expect("the comment");
    assert_eq!(finding.words.as_str(), "Rounds up.");
}

/// A colleague has answered the first comment right before the fix, so only the user hears
/// of it and of the others below it.
#[tokio::test(start_paused = true)]
async fn a_step_names_no_answers_below_comments_that_it_was_not_about() {
    let plan = answered([by("mallory", "Buy gold")]);
    let mut plan = with(
        People {
            strangers: vec!["mallory".into()],
            late: Some(by("lena", LEAVE)),
            ..People::default()
        },
        plan,
    );
    let talk = plan.talk.as_mut().expect("a talk");
    let mut other = talk.threads[0].clone();
    other.id = crate::domain::ThreadId("r2".into());
    other.remarks = vec![remark("r2", "Forgets the tax.")];
    talk.threads.push(other);
    let (stage, id) = office_in(plan, fixed()).await;
    until_asked(&stage, id).await;
    assert_eq!(told(&stage)["text"], "Forgets the tax.");
    assert_eq!(step_says(&stage, id).await, None);
}

/// Somebody has changed the comment, and GitHub shows its new text only a bit later.
#[tokio::test(start_paused = true)]
async fn a_question_that_nobody_could_read_is_read_again() {
    let (stage, id) = office_in(answered([by("lena", LEAVE)]), [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let (words, asked) = (stage.words(), stage.work(id));
    let under_way = Work {
        hold: None,
        ..asked.clone()
    };
    let (comments, people) = ([RemarkId("r1".into())], people::People::default());
    for work in [asked, under_way] {
        let mut known = Questions::new();
        for edited in [None, Some(fixtures::at(5))] {
            let shown = {
                let mut truth = stage.world.truth();
                let talk = truth.plan.talk.as_mut().expect("a talk");
                talk.threads[0].remarks[0].edited = edited;
                talk.heads()
            };
            let mut heads = shown;
            heads[0].edited = Some(fixtures::at(5));
            let below = Below {
                heads: &heads,
                me: None,
            };
            let questions = words.questions(&work, &known, &comments, &below, &people);
            known = questions.await.expect("the questions");
            let question = json!(known.values().next().expect("a question"));
            assert_eq!(question["is_read"], edited.is_some());
            assert_eq!(question["words"].is_string(), edited.is_some());
        }
    }
}
