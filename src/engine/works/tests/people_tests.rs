//! Whose answers below a comment of an AI count. Everybody can write below a comment in a
//! public repo.

use serde_json::{Value, json};

use super::super::bots::Readers;
use super::super::people::{self, Below};
use super::answer_tests::{fixed_in, pushed, said, until_asked};
use super::fix_tests::*;
use super::review_tests::*;
use super::*;
use crate::domain::review::Decision;
use crate::domain::work::{Answerer, PersonsAnswer};
use crate::domain::{Answered, Remark, Same};
use crate::secrets::Secret;

const LEAVE: &str = "Leave it as it is.";
/// Long enough for many looks at GitHub.
pub const LOOKS: Duration = Duration::from_secs(60 * 60);

pub fn by(who: &str, text: &str) -> Remark {
    Remark {
        author: Person {
            id: who.into(),
            name: who.into(),
        },
        from_ai: false,
        is_bot: false,
        edited_by: None,
        ..remark(&format!("of-{who}"), text)
    }
}

pub fn answered(answers: impl IntoIterator<Item = Remark>) -> Plan {
    let mut plan = remarked("Rounds down.");
    let talk = plan.talk.as_mut().expect("a talk");
    talk.threads[0].remarks.extend(answers);
    plan
}

fn with(people: People, plan: Plan) -> Plan {
    let people = Box::new(people);
    Plan { people, ..plan }
}

pub fn fixed() -> [Turn; 3] {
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
pub fn told(stage: &Stage) -> Value {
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
pub async fn question(stage: &Stage, id: WorkId) -> AskedPoint {
    let asked = stage.works.page(id).await.expect("a page").to_settle;
    match asked.expect("a question").what {
        Unsettled::Disputed(mut dispute) if dispute.points.len() == 1 => dispute.points.remove(0),
        _ => panic!("another question"),
    }
}

fn answers(asked: &AskedPoint) -> Vec<(String, Answerer, String)> {
    let of = |one: &PersonsAnswer| (one.name.clone(), one.who, one.text.clone());
    asked.answers.shown.iter().map(of).collect()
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
    let shown = &asked.answers;
    let counts = (shown.shown.len(), shown.more, shown.more_with_say);
    assert_eq!(counts, (10, 2, 2));
    let finding = asked.finding.as_ref().expect("the comment");
    assert_eq!(finding.words.as_str(), "Shows ***.");
    assert!(
        shown.shown[0].text.starts_with("2 *** a"),
        "{:?}",
        shown.shown[0].text
    );
    assert_eq!(shown.shown[0].text.chars().count(), 2_001);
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

/// Twenty strangers below one comment, and one more below another. GitHub is only asked about
/// the first ones, and that has to stay so at each look, or the work would never go on.
#[tokio::test(start_paused = true)]
async fn very_many_strangers_never_stop_a_work() {
    let names: Vec<String> = (0..21).map(|number| format!("m{number}")).collect();
    let mut plan = with(
        People {
            strangers: names.clone(),
            ..People::default()
        },
        answered(names[..20].iter().map(|name| by(name, LEAVE))),
    );
    let again = [Turn::fixes("+tax"), says("gone")];
    let turns = fixed().into_iter().chain(again);
    let talk = plan.talk.as_mut().expect("a talk");
    let mut other = talk.threads[0].clone();
    other.id = crate::domain::ThreadId("r2".into());
    other.remarks = vec![remark("r2", "Forgets the tax."), by("m20", LEAVE)];
    talk.threads.push(other);
    let (stage, id) = office_in(plan, turns).await;
    let again = Open::Remark(RemarkId("r2".into()));
    let hold = stage.until_held(id).await;
    assert_eq!(hold, Hold::Needs(Need::Disputed(vec![again.clone()])));
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked), [answer("m20", Answerer::Unknown, LEAVE)]);

    // The other comment is fixed by now.
    let before = jobs(&stage).len();
    let wants = stage.works.decide(id, again, Decision::Wants).await;
    assert_eq!(wants, Ok(()));
    let is_told = |_: &WorkState| jobs(&stage).len() > before;
    stage.until(id, "the fix", is_told).await;
    assert_eq!(jobs(&stage)[before].data["comments"][0]["user_wants"], true);
}

/// Whichever comments a look is about, the same people have to be among the first ones.
#[test]
fn the_first_people_stay_the_first_ones_for_fewer_comments() {
    let mut plan = answered([by("a", LEAVE), by("b", LEAVE)]);
    let talk = plan.talk.as_mut().expect("a talk");
    let mut other = talk.threads[0].clone();
    other.id = crate::domain::ThreadId("r2".into());
    other.remarks = vec![remark("r2", "Forgets the tax."), by("c", LEAVE)];
    talk.threads.push(other);
    let below = Below {
        heads: &talk.heads(),
        same: &Same::default(),
        me: None,
    };
    let [one, two] = ["r1", "r2"].map(|id| RemarkId(id.into()));
    for comments in [[one.clone(), two.clone()], [two, one]] {
        let others = below.others(&comments, &Readers::Team).into_iter();
        let others: String = others.map(|person| &*person.id).collect();
        assert_eq!(others, "abc");
    }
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

/// The comments of a review stay hidden until it is sent, and the user can have written
/// something in the meantime.
#[tokio::test(start_paused = true)]
async fn the_user_decides_about_an_answer_that_was_sent_after_theirs() {
    let mine = |second| Remark {
        at: fixtures::at(second),
        ..by(ME, "Use up.")
    };
    let sent_late = |second| Remark {
        at: fixtures::at(2),
        sent: Some(fixtures::at(second)),
        ..by("lena", LEAVE)
    };
    let changed_first = Remark {
        edited: Some(fixtures::at(3)),
        ..sent_late(7)
    };
    // The user hadn't seen it either if their own answer waited in a review.
    let mine_waited = Remark {
        sent: Some(fixtures::at(9)),
        ..mine(5)
    };
    let nobody_knows_when = Remark {
        sent: None,
        ..sent_late(7)
    };
    for (theirs, mine) in [
        (sent_late(7), mine(5)),
        (sent_late(5), mine(5)),
        (nobody_knows_when, mine(5)),
        (changed_first, mine(5)),
        (sent_late(7), mine_waited),
    ] {
        let (stage, id) = office_in(answered([theirs, mine]), [finds_nothing()]).await;
        until_asked(&stage, id).await;
        assert_eq!(jobs(&stage).len(), 3, "an agent was started for it");
        let shown = answers(&question(&stage, id).await);
        assert_eq!(shown[0], answer("lena", Answerer::Writer, LEAVE));
    }

    let (stage, id) = office_in(answered([sent_late(4), mine(5)]), fixed()).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(told(&stage)["replies"], json!([LEAVE, "Use up."]));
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

/// The comment "r1" and what the same AI says again in a new thread, as "r2".
fn said_twice(answers: impl IntoIterator<Item = Remark>) -> Plan {
    let mut plan = answered([]);
    let talk = plan.talk.as_mut().expect("a talk");
    talk.threads[0].about = Some((4, 4));
    let mut again = talk.threads[0].clone();
    again.id = crate::domain::ThreadId("r2".into());
    again.remarks = vec![Remark {
        at: fixtures::at(3),
        ..remark("r2", "Rounds down.")
    }];
    talk.threads.push(again);
    talk.threads[0].remarks.extend(answers);
    assert_eq!(talk.repeats().len(), 1);
    plan
}

/// Otherwise the agent would start without them.
#[tokio::test(start_paused = true)]
async fn an_answer_counts_for_what_the_ai_says_again_too() {
    // Nobody asks about the first one any more if its thread is resolved.
    for is_resolved in [false, true] {
        let mut plan = said_twice([by("lena", LEAVE)]);
        let first = &mut plan.talk.as_mut().expect("a talk").threads[0];
        first.is_resolved = is_resolved;
        first.remarks[0].open = !is_resolved;
        first.remarks[0].answer = is_resolved.then_some(Answered::Resolved);
        let (stage, id) = office_in(plan, fixed()).await;
        let hold = stage.until_held(id).await;
        assert_eq!(jobs(&stage).len(), 3, "an agent was started for it");
        let Hold::Needs(Need::Disputed(open)) = hold else {
            panic!("{hold:?}");
        };
        let again = Open::Remark(RemarkId("r2".into()));
        let expected = [comment(), again.clone()];
        assert_eq!(open, expected[usize::from(is_resolved)..]);

        let asked = stage.works.page(id).await.expect("a page").to_settle;
        let Unsettled::Disputed(dispute) = asked.expect("a question").what else {
            panic!("another question");
        };
        for asked in &dispute.points {
            assert_eq!(answers(asked), [answer("lena", Answerer::Writer, LEAVE)]);
        }
        for point in open {
            let wants = stage.works.decide(id, point, Decision::Wants).await;
            assert_eq!(wants, Ok(()));
        }
        let is_told = |_: &WorkState| jobs(&stage).len() > 3;
        stage.until(id, "the fix", is_told).await;
        let told = fix(&stage).data["comments"].clone();
        for told in told.as_array().expect("comments") {
            assert_eq!(told["replies"], json!([LEAVE]), "{told}");
        }
    }
}

/// The user has answered the first of them, so there is nothing to ask.
#[tokio::test(start_paused = true)]
async fn the_word_of_the_user_counts_for_what_the_ai_says_again_too() {
    let mine = Remark {
        at: fixtures::at(2),
        ..by(ME, "Use up.")
    };
    let blank = Remark {
        id: RemarkId("blank".into()),
        at: fixtures::at(4),
        ..by(ME, "\u{200b}")
    };
    let mut plan = said_twice([by("lena", LEAVE), mine, blank]);
    let first = &mut plan.talk.as_mut().expect("a talk").threads[0];
    first.is_resolved = true;
    first.remarks[0].open = false;
    first.remarks[0].answer = Some(Answered::Resolved);
    let (stage, id) = office_in(plan, fixed()).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(told(&stage)["replies"], json!([LEAVE, "Use up."]));
    let words = step_says(&stage, id).await.expect("words");
    let both = "\"Rounds down.\", answered with \"Use up.\"";
    assert!(words.contains(both), "{words}");
}

/// Only what stands above their words in the same thread is surely known to them.
#[tokio::test(start_paused = true)]
async fn the_word_of_the_user_in_another_thread_leaves_the_question() {
    let mine = Remark {
        at: fixtures::at(5),
        ..by(ME, "Thanks, I will look.")
    };
    let mut plan = said_twice([mine]);
    let talk = plan.talk.as_mut().expect("a talk");
    talk.threads[1].remarks.push(Remark {
        at: fixtures::at(4),
        ..by("lena", LEAVE)
    });
    let (stage, id) = office_in(plan, fixed()).await;
    let hold = stage.until_held(id).await;
    assert_eq!(jobs(&stage).len(), 3, "an agent was started for it");
    let again = Open::Remark(RemarkId("r2".into()));
    let both = Hold::Needs(Need::Disputed(vec![comment(), again]));
    assert_eq!(hold, both);
}

/// Otherwise a question would never count as new enough.
#[test]
fn the_pull_request_names_the_same_answers_as_its_talk() {
    let late = Remark {
        at: fixtures::at(6),
        ..by("lena", LEAVE)
    };
    let mut talk = said_twice([late]).talk.expect("a talk");
    talk.threads[1].remarks.push(Remark {
        at: fixtures::at(4),
        ..by("nina", "Do change it.")
    });
    let below = Below {
        heads: &talk.heads(),
        same: &Same::of(&talk.repeats()),
        me: None,
    };
    for id in ["r1", "r2"].map(|id| RemarkId(id.into())) {
        let (_, answers) = below.all_of(&id).expect("the comment");
        let answers: Vec<_> = answers.into_iter().map(|(seen, _)| seen).collect();
        let whole = talk.answers().to(&id).into_iter();
        assert_eq!(answers, whole.map(Remark::as_seen).collect::<Vec<_>>());
        assert_eq!(answers[0].id.0, "of-nina");
    }
}

/// Both comments have the same answers.
#[tokio::test(start_paused = true)]
async fn an_answer_of_a_stranger_is_named_once_if_the_ai_says_it_twice() {
    let plan = with(
        People {
            strangers: vec!["mallory".into()],
            ..People::default()
        },
        said_twice([by("mallory", LEAVE)]),
    );
    let (stage, id) = office_in(plan, fixed()).await;
    let is_over = |state: &WorkState| state.saved.work.phase != Phase::Doing(Step::Fix);
    let is_told = |_: &WorkState| jobs(&stage).len() > 3;
    stage.until(id, "the fix", is_told).await;
    stage.until(id, "its end", is_over).await;
    let words = step_says(&stage, id).await.expect("words");
    assert_eq!(words.matches("mallory").count(), 1, "{words}");
}

/// Nobody has read who wrote them.
#[tokio::test(start_paused = true)]
async fn the_user_decides_if_a_thread_is_too_long_to_read() {
    let plan = |answers| {
        let mut plan = answered(answers);
        plan.talk.as_mut().expect("a talk").threads[0].unread = 3;
        plan.people.strangers = vec!["mallory".into()];
        plan
    };
    // What the user has written there is older than what nobody has read.
    for first in [None, Some(by("mallory", LEAVE)), Some(by(ME, "Use up."))] {
        let (stage, id) = office_in(plan(first), fixed()).await;
        until_asked(&stage, id).await;
        assert_eq!(jobs(&stage).len(), 3, "an agent was started for it");
        assert_eq!(question(&stage, id).await.answers.unread, 3);

        // There is one more once the user has decided, but not a second time.
        stage
            .world
            .truth()
            .plan
            .talk
            .as_mut()
            .expect("a talk")
            .threads[0]
            .unread = 4;
        for unread in [3, 4] {
            until_asked(&stage, id).await;
            assert_eq!(question(&stage, id).await.answers.unread, unread);
            let wants = stage.works.decide(id, comment(), Decision::Wants).await;
            assert_eq!(wants, Ok(()));
            let is_new = |state: &WorkState| state.saved.work.hold.is_none();
            stage.until(id, "the next look", is_new).await;
        }
        stage.until_phase(id, Phase::Clean).await;
        assert_eq!(told(&stage)["unread_replies"], 4);
    }
}

/// In a public repo, everybody can write as much as they like.
#[tokio::test(start_paused = true)]
async fn strangers_never_push_the_answer_of_a_colleague_out_of_the_question() {
    let many = |who: &'static str, count: usize| {
        (0..count).map(move |number| Remark {
            id: RemarkId(format!("{who}{number}")),
            at: fixtures::at(5),
            ..by(who, "Buy gold")
        })
    };
    let known = [by("lena", LEAVE), by("sam", "Why?")].into_iter();
    let plan = with(
        People {
            strangers: vec!["mallory".into()],
            unknown: vec!["sam".into()],
            ..People::default()
        },
        answered(known.chain(many("mallory", 12))),
    );
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    let first = [
        answer("lena", Answerer::Writer, LEAVE),
        answer("sam", Answerer::Unknown, "Why?"),
    ];
    assert_eq!(answers(&asked)[..2], first);
    let shown = &asked.answers;
    let counts = (shown.shown.len(), shown.more, shown.more_with_say);
    assert_eq!(counts, (10, 4, 0));
}

/// The agent gets the newest ones with words, so the user has to see these.
#[tokio::test(start_paused = true)]
async fn answers_without_words_never_push_out_others() {
    let blank = (0..10).map(|number| Remark {
        id: RemarkId(format!("a{number}")),
        at: fixtures::at(5),
        ..by("lena", "\u{200b}")
    });
    let plan = answered([by("lena", LEAVE)].into_iter().chain(blank));
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked)[0].2, LEAVE);
    let shown = &asked.answers;
    assert_eq!((shown.shown.len(), shown.more_with_say), (10, 1));
}

/// The same for a stranger who was allowed to change an answer before.
#[tokio::test(start_paused = true)]
async fn answers_changed_by_strangers_never_push_out_others() {
    let mallory = by("mallory", "").author;
    let changed = (0..10).map(|number| Remark {
        id: RemarkId(format!("a{number}")),
        at: fixtures::at(5),
        edited: Some(fixtures::at(6)),
        edited_by: Some(mallory.clone()),
        ..by("lena", "Buy gold.")
    });
    let plan = with(
        People {
            strangers: vec!["mallory".into()],
            ..People::default()
        },
        answered([by("jonas", LEAVE)].into_iter().chain(changed)),
    );
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked)[0].2, LEAVE);
    let shown = &asked.answers;
    assert_eq!((shown.more, shown.more_with_say), (1, 0));
}

/// The page would say nothing, and what the user decides there would count as if they had
/// read it.
#[tokio::test(start_paused = true)]
async fn nobody_is_asked_before_the_question_can_be_read() {
    let plan = with(
        People {
            hides_talk: true,
            ..People::default()
        },
        answered([by("lena", LEAVE)]),
    );
    let (stage, id) = office_in(plan, [finds_nothing()]).await;
    let is_read = |_: &WorkState| !stage.world.truth().looked.is_empty();
    stage.until(id, "a look at the talk", is_read).await;
    let work = stage.work(id);
    assert_eq!(work.hold, None);
    assert!(notes(&stage, id).iter().all(|note| note.id != "asked"));
    stage.world.truth().plan.people.hides_talk = false;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked), [answer("lena", Answerer::Writer, LEAVE)]);
}

/// Without the answer, nobody would know why they are asked.
#[tokio::test(start_paused = true)]
async fn nobody_is_asked_about_an_answer_that_is_gone_by_now() {
    let (stage, id) = office_in(answered([by("lena", LEAVE)]), [finds_nothing()]).await;
    until_asked(&stage, id).await;
    let mut saved = stage.state(id).saved;
    saved.work.hold = None;
    let words = stage.words();
    let findings = words.findings(&saved.work).await.expect("the notes");
    let talk = {
        let mut truth = stage.world.truth();
        let talk = truth.plan.talk.as_mut().expect("a talk");
        let before = talk.clone();
        talk.threads[0].remarks.pop();
        // So that the question is read again.
        talk.threads[0].remarks[0].edited = Some(fixtures::at(5));
        before
    };
    let mut heads = talk.heads();
    heads[0].edited = Some(fixtures::at(5));
    let below = Below {
        heads: &heads,
        same: &Same::default(),
        me: None,
    };
    let (comments, people) = ([RemarkId("r1".into())], people::People::default());
    let known = (&below, &people);
    let questions = words.questions(&*words.github, &saved, &findings, &comments, known);
    let Err(failure) = questions.await else {
        panic!("a question without an answer");
    };
    assert!(failure.again);
}

/// The database can be damaged while the page is open. Nobody could answer it then.
#[tokio::test(start_paused = true)]
async fn a_lost_question_is_read_again() {
    let (stage, id) = office_in(answered([by("lena", LEAVE)]), [finds_nothing()]).await;
    until_asked(&stage, id).await;
    stage.damage("UPDATE findings SET json = '[]' WHERE id = 'asked'");
    sleep(LOOKS).await;
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked), [answer("lena", Answerer::Writer, LEAVE)]);
}

/// It comes between the look at the pull request and the one at the talk.
#[tokio::test(start_paused = true)]
async fn an_answer_that_the_user_has_read_is_not_asked_about_again() {
    let nina = Remark {
        at: fixtures::at(2),
        ..by("nina", "Do change it.")
    };
    let plan = with(
        People {
            late: Some(nina),
            ..People::default()
        },
        answered([by("lena", LEAVE)]),
    );
    let (stage, id) = office_in(plan, fixed()).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    let both = [
        answer("lena", Answerer::Writer, LEAVE),
        answer("nina", Answerer::Writer, "Do change it."),
    ];
    assert_eq!(answers(&asked), both);
    let wants = stage.works.decide(id, comment(), Decision::Wants).await;
    assert_eq!(wants, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
}

/// The page is open while the answer comes, so nobody knows whether the user has seen it.
#[tokio::test(start_paused = true)]
async fn an_answer_during_a_disagreement_is_asked_about_afterwards() {
    let turns = [finds_nothing(), rejects(WHY), says("still_there")];
    let turns = turns.into_iter().chain([Turn::fixes("+up"), says("gone")]);
    let (stage, id) = office_in(answered([]), turns).await;
    until_asked(&stage, id).await;
    {
        let mut truth = stage.world.truth();
        let talk = truth.plan.talk.as_mut().expect("a talk");
        talk.threads[0].remarks.push(by("lena", LEAVE));
    }
    sleep(LOOKS).await;
    assert_eq!(answers(&question(&stage, id).await), []);
    let started = jobs(&stage).len();
    let is_new = |state: &WorkState| state.saved.work.hold.is_none();
    let wants = stage.works.decide(id, comment(), Decision::Wants).await;
    assert_eq!(wants, Ok(()));
    stage.until(id, "the next look", is_new).await;
    until_asked(&stage, id).await;
    assert_eq!(jobs(&stage).len(), started, "an agent was started for it");
    let asked = question(&stage, id).await;
    assert_eq!(answers(&asked), [answer("lena", Answerer::Writer, LEAVE)]);
    let wants = stage.works.decide(id, comment(), Decision::Wants).await;
    assert_eq!(wants, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
}

/// Without a trace of it, nobody would know why they are asked.
#[tokio::test(start_paused = true)]
async fn an_answer_without_words_is_part_of_the_question() {
    let plan = with(
        People {
            strangers: vec!["mallory".into()],
            ..People::default()
        },
        answered([by("mallory", " "), by("lena", "\u{200b}")]),
    );
    let (stage, id) = office_in(plan, fixed()).await;
    until_asked(&stage, id).await;
    let asked = question(&stage, id).await;
    let both = [
        answer("mallory", Answerer::Reader, ""),
        answer("lena", Answerer::Writer, ""),
    ];
    assert_eq!(answers(&asked), both);
    let wants = stage.works.decide(id, comment(), Decision::Wants).await;
    assert_eq!(wants, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(told(&stage).get("replies"), None);
    let words = step_says(&stage, id).await.expect("words");
    let expected = "answered by \"mallory\" with something that can't be shown here";
    assert!(words.contains(expected), "{words}");
}

/// Nobody can tell which of the two was first.
#[tokio::test(start_paused = true)]
async fn an_answer_in_the_same_second_as_that_of_the_user_is_asked_about() {
    let (stage, id) = office_in(
        answered([by("lena", LEAVE), by(ME, "Use up.")]),
        [finds_nothing()],
    )
    .await;
    until_asked(&stage, id).await;
}
