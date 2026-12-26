//! What is saved at the comments of other AIs once they are settled, and what an answer
//! that is there already changes.

use super::fix_tests::*;
use super::review_tests::*;
use super::*;
use crate::domain::Answered;
use crate::domain::review::Decision;

fn r1() -> RemarkId {
    RemarkId("r1".into())
}

fn saved(stage: &Stage) -> Option<OwnAnswer> {
    stage.world.truth().answers.get(&r1()).cloned()
}

/// What it says, and whether it is from an agent.
fn said(stage: &Stage) -> Option<(Answered, bool)> {
    saved(stage).map(|own| (own.answer, own.by_agent))
}

fn no(why: &str) -> Answered {
    Answered::Rejected(why.into())
}

fn fixed_in(commit: Sha) -> Answered {
    Answered::Fixed {
        commit,
        in_branch: None,
    }
}

fn pushed(stage: &Stage, id: WorkId) -> Sha {
    stage.work(id).pushed.expect("a commit")
}

fn own(answer: Answered) -> OwnAnswer {
    OwnAnswer {
        answer,
        at: fixtures::at(1),
        edited: None,
        by_agent: false,
    }
}

fn comments() -> Plan {
    remarked("Rounds down.")
}

/// Changes the only comment on GitHub.
fn edit(stage: &Stage, text: &str, at: i64) {
    let mut truth = stage.world.truth();
    let talk = truth.plan.talk.as_mut().expect("a talk");
    let remark = &mut talk.threads[0].remarks[0];
    remark.text = text.into();
    remark.edited = Some(fixtures::at(at));
}

async fn until_asked(stage: &Stage, id: WorkId) {
    let hold = stage.until_held(id).await;
    assert_eq!(hold, Hold::Needs(Need::Disputed(vec![comment()])));
}

/// The writer has rejected the comment, and the reviewer agrees.
async fn agreed(then: impl IntoIterator<Item = Turn>) -> (Stage, WorkId) {
    let turns = [finds_nothing(), rejects(WHY), says("gone")];
    let (stage, id) = office_in(comments(), turns.into_iter().chain(then)).await;
    stage.until_phase(id, Phase::Clean).await;
    (stage, id)
}

#[tokio::test(start_paused = true)]
async fn a_rejection_is_saved_once_the_reviewer_agrees() {
    let (stage, _) = agreed([]).await;
    assert_eq!(said(&stage), Some((no(WHY), true)));
    assert_eq!(stage.world.truth().answered.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_fix_is_saved_once_the_reviewer_sees_it() {
    let turns = [finds_nothing(), Turn::fixes("+up"), says("gone")];
    let (stage, id) = office_in(comments(), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let fixed = fixed_in(pushed(&stage, id));
    assert_eq!(said(&stage), Some((fixed, true)));
}

/// The writer must not settle it alone, also not for `:merge`.
#[tokio::test(start_paused = true)]
async fn the_word_of_the_writer_alone_saves_nothing() {
    for (turn, now) in [
        (rejects(WHY), "still_there"),
        (Turn::fixes("+up"), "still_there"),
        (Turn::fixes("+up"), "unsure"),
    ] {
        let more = [Turn::fixes("+a"), says(now), Turn::fixes("+b"), says(now)];
        let turns = [finds_nothing(), turn, says(now)].into_iter().chain(more);
        let (stage, id) = office_in(comments(), turns).await;
        stage.until_held(id).await;
        assert_eq!(stage.world.truth().answered, [], "{now}");
    }
}

#[tokio::test(start_paused = true)]
async fn what_the_user_leaves_is_saved_as_their_answer() {
    let turns = [finds_nothing(), rejects(WHY), says("still_there")];
    let (stage, id) = office_in(comments(), turns).await;
    until_asked(&stage, id).await;
    let decided = stage.works.decide(id, comment(), leaves("Not now")).await;
    assert_eq!(decided, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(said(&stage), Some((no("Not now"), false)));
}

/// Then it counts as open again, and only the user can say what they meant.
#[tokio::test(start_paused = true)]
async fn an_answer_that_the_user_takes_back_is_a_question_and_not_saved_again() {
    let (stage, id) = agreed([Turn::fixes("+up"), says("gone")]).await;
    stage.world.truth().answers.clear();
    until_asked(&stage, id).await;
    assert_eq!(saved(&stage), None);

    let decided = stage.works.decide(id, comment(), Decision::Wants).await;

    assert_eq!(decided, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    let fixed = fixed_in(pushed(&stage, id));
    assert_eq!(said(&stage), Some((fixed, true)));
}

#[tokio::test(start_paused = true)]
async fn the_user_can_leave_it_again_after_taking_it_back() {
    let (stage, id) = agreed([]).await;
    for why in ["Not now", "Not now"] {
        stage.world.truth().answers.clear();
        until_asked(&stage, id).await;
        let decided = stage.works.decide(id, comment(), leaves(why)).await;
        assert_eq!(decided, Ok(()));
        stage.until_phase(id, Phase::Clean).await;
        assert_eq!(said(&stage), Some((no(why), false)));
    }
}

#[tokio::test(start_paused = true)]
async fn a_fix_that_the_user_takes_back_is_done_again() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+up"),
        says("gone"),
        Turn::fixes("+down"),
        says("gone"),
    ];
    let (stage, id) = office_in(comments(), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let first = pushed(&stage, id);
    stage.world.truth().answers.clear();
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;
    let second = pushed(&stage, id);
    assert_ne!(first, second);
    assert_eq!(said(&stage), Some((fixed_in(second), true)));
}

/// It needs no agent any more, whoever has answered.
#[tokio::test(start_paused = true)]
async fn what_the_user_has_answered_starts_no_agent() {
    let (stage, id) = office_in(comments(), [finds_nothing()]).await;
    let answer = own(no("On purpose"));
    stage.world.truth().answers.insert(r1(), answer.clone());
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 3);
    assert_eq!(saved(&stage), Some(answer));
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_comes_before_the_agent_begins_counts_too() {
    let (stage, id) = office_in(comments(), [finds_nothing()]).await;
    until_fix_waits(&stage, id).await;
    let answer = own(no("On purpose"));
    stage.world.truth().answers.insert(r1(), answer);
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 3);
}

#[tokio::test(start_paused = true)]
async fn an_agent_never_replaces_the_answer_of_the_user() {
    let turns = [finds_nothing(), rejects(WHY), says("gone")];
    let (stage, id) = office_in(comments(), turns).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_step(id, Step::Review).await;
    let answer = own(no("On purpose"));
    stage.world.truth().answers.insert(r1(), answer.clone());
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(saved(&stage), Some(answer));
}

/// The agent says the same, so nobody has to judge its reason.
#[tokio::test(start_paused = true)]
async fn an_answer_of_the_user_during_the_fix_needs_no_review() {
    let (stage, id) = office_in(comments(), [finds_nothing(), rejects(WHY)]).await;
    let is_asked = |_: &WorkState| jobs(&stage).len() == 4;
    stage.until(id, "a fix", is_asked).await;
    let answer = own(no("On purpose"));
    stage.world.truth().answers.insert(r1(), answer.clone());
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(saved(&stage), Some(answer));
}

/// The reason was about other words.
#[tokio::test(start_paused = true)]
async fn a_rejected_comment_with_a_new_text_is_reviewed_again() {
    let (stage, id) = agreed([says("still_there")]).await;
    edit(&stage, "Rounds down, and forgets yen.", 9);
    until_asked(&stage, id).await;
    let words = jobs(&stage)[5].data["earlier"][0]["words"].clone();
    assert_eq!(words, "Rounds down, and forgets yen.");

    let decided = stage.works.decide(id, comment(), leaves("Not now")).await;
    assert_eq!(decided, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    let now = saved(&stage).expect("an answer");
    assert_eq!(
        (now.answer, now.edited),
        (no("Not now"), Some(fixtures::at(9)))
    );
}

/// The user has only read the old text.
#[tokio::test(start_paused = true)]
async fn what_the_user_leaves_counts_only_for_the_text_that_they_saw() {
    let turns = [
        finds_nothing(),
        rejects(WHY),
        says("still_there"),
        says("still_there"),
    ];
    let (stage, id) = office_in(comments(), turns).await;
    until_asked(&stage, id).await;
    edit(&stage, "It loses money.", 9);
    let decided = stage.works.decide(id, comment(), leaves("Not now")).await;
    assert_eq!(decided, Ok(()));
    stage.until_step(id, Step::Review).await;
    until_asked(&stage, id).await;
    assert_eq!(saved(&stage), None);
    let words = jobs(&stage)[5].data["earlier"][0]["words"].clone();
    assert_eq!(words, "It loses money.");
}

/// Otherwise nobody would know any more whether the branch has it.
#[tokio::test(start_paused = true)]
async fn a_fix_stays_settled_after_the_next_push() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+up"),
        says("gone"),
        Turn::fixes("+blue"),
        finds_nothing(),
    ];
    let (stage, id) = office_in(comments(), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let first = pushed(&stage, id);
    stage.wish(id, Wish::SendBack("Make it blue".into())).await;
    stage.until_step(id, Step::Push).await;
    stage.until_phase(id, Phase::Clean).await;
    let second = pushed(&stage, id);
    assert_ne!(first, second);
    assert_eq!(said(&stage), Some((fixed_in(second), true)));
}

/// The user has named an older commit of the same branch.
#[tokio::test(start_paused = true)]
async fn a_fix_of_the_user_counts_if_the_work_has_pushed_it() {
    let turns = [finds_one(), Turn::fixes("+yen"), says("gone")];
    let (stage, id) = office_in(comments(), turns).await;
    stage.until_step(id, Step::Review).await;
    let answer = own(fixed_in(pushed(&stage, id)));
    stage.world.truth().answers.insert(r1(), answer.clone());
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_ne!(answer.answer, fixed_in(pushed(&stage, id)));
    assert_eq!(saved(&stage), Some(answer));
}

/// An agent would fix what is settled, for money.
#[tokio::test(start_paused = true)]
async fn nothing_goes_on_while_nobody_can_read_the_answers() {
    let turns = [finds_nothing(), rejects(WHY), says("gone")];
    let (stage, id) = office_in(comments(), turns).await;
    stage.world.truth().plan.hides_answers = true;
    stage.until_step(id, Step::Review).await;
    stage
        .until(id, "a wait", |state| {
            let wait = state.saved.work.wait;
            wait.is_some_and(|wait| wait.why == Why::Unreachable)
        })
        .await;
    assert_eq!(jobs(&stage).len(), 3);
    stage.world.truth().plan.hides_answers = false;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(said(&stage), Some((no(WHY), true)));
}

/// Copilot reads all of it anew each time.
#[tokio::test(start_paused = true)]
async fn a_repeat_of_a_rejected_comment_starts_no_agent() {
    let (stage, id) = agreed([finds_nothing()]).await;
    {
        let mut truth = stage.world.truth();
        let talk = truth.plan.talk.as_mut().expect("a talk");
        talk.threads[0].about = Some((4, 4));
        let mut again = talk.threads[0].clone();
        again.id = crate::domain::ThreadId("r2".into());
        again.remarks[0].id = RemarkId("r2".into());
        again.remarks[0].at = fixtures::at(9);
        talk.threads.push(again);
    }
    sleep(Duration::from_secs(60 * 60)).await;
    let work = stage.work(id);
    assert_eq!((work.phase, work.hold), (Phase::Clean, None));
    assert_eq!(jobs(&stage).len(), 5);
}

/// Whatever is saved first, the rest follows at the next start, and nothing twice.
#[tokio::test(start_paused = true)]
async fn an_engine_that_dies_while_it_saves_an_answer_saves_it_later() {
    for turns in [
        [finds_nothing(), rejects(WHY)],
        [finds_nothing(), Turn::fixes("+up")],
    ] {
        for after in 1..=12 {
            // It can die before the end of the review is saved.
            let turns = turns
                .clone()
                .into_iter()
                .chain([says("gone"), says("gone")]);
            let (mut stage, id) = office_in(comments(), turns).await;
            stage.until_step(id, Step::Fix).await;
            stage.until_step(id, Step::Review).await;
            sleep(LONG / 2).await;
            let world = &stage.world;
            world.die_at(Some(world.points() + after));
            tokio::select! {
                () = stage.until_phase(id, Phase::Clean) => {}
                () = stage.world.died.notified() => {}
            }
            stage.world.die_at(None);
            stage.restart().await;
            stage.until_phase(id, Phase::Clean).await;
            let is_there = said(&stage).is_some_and(|(_, by_agent)| by_agent);
            assert!(is_there, "after {after}");
            assert_eq!(stage.world.truth().answered.len(), 1, "after {after}");
        }
    }
}
