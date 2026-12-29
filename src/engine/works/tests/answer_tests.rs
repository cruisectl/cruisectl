//! What is saved at the comments of other AIs once they are settled, and what an answer
//! that is there already changes.

use serde_json::json;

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
pub fn said(stage: &Stage) -> Option<(Answered, bool)> {
    saved(stage).map(|own| (own.answer, own.by_agent))
}

fn no(why: &str) -> Answered {
    Answered::Rejected(why.into())
}

pub fn fixed_in(commit: Sha) -> Answered {
    Answered::Fixed {
        commit,
        in_branch: None,
    }
}

pub fn pushed(stage: &Stage, id: WorkId) -> Sha {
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

pub async fn until_asked(stage: &Stage, id: WorkId) {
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

/// They can become rules for the repo later.
#[tokio::test(start_paused = true)]
async fn the_comments_that_a_work_reads_are_told_on() {
    let (stage, id) = agreed([]).await;
    let pr = stage.saved(id).work.pr;
    let truth = stage.world.truth();
    let talk = truth.plan.talk.clone();
    let (login, of, heard) = truth.heard.last().cloned().expect("heard");
    assert_eq!((Some(of), Some(heard)), (pr, talk));
    assert_eq!(login + 1, truth.logins, "the login from before the look");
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

/// The reviewer looks at it once more, since the branch could have lost it.
#[tokio::test(start_paused = true)]
async fn a_fix_stays_settled_after_the_next_push() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+up"),
        says("gone"),
        Turn::fixes("+blue"),
        says("gone"),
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
    stage.until_step(id, Step::Review).await;
    stage
        .until(id, "a review", |_| jobs(&stage).len() == 3)
        .await;
    stage.world.truth().plan.hides_answers = true;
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

/// Mostly it is saved at the next start. If the engine has only noted that it is saved, nobody
/// can tell any more whether the user has taken it back, so they are asked, or it is fixed
/// again.
#[tokio::test(start_paused = true)]
async fn an_engine_that_dies_while_it_saves_an_answer_never_saves_it_twice() {
    for (settles, again) in [
        (rejects(WHY), None),
        (Turn::fixes("+up"), Some(Turn::fixes("+again"))),
    ] {
        let mut lost = 0;
        for after in 1..=25 {
            // It can die before the end of the review is saved.
            let turns = [finds_nothing(), settles.clone(), says("gone")];
            let turns = turns.into_iter().chain(again.clone()).chain([says("gone")]);
            let (mut stage, id) = office_in(comments(), turns).await;
            stage.until_step(id, Step::Fix).await;
            stage.until_step(id, Step::Review).await;
            stage
                .until(id, "a review", |_| jobs(&stage).len() == 5)
                .await;
            sleep(LONG / 2).await;
            let world = &stage.world;
            world.die_at(Some(world.points() + after));
            tokio::select! {
                () = stage.until_phase(id, Phase::Clean) => {}
                () = stage.world.died.notified() => {}
            }
            stage.world.die_at(None);
            let is_noted = notes(&stage, id).iter().any(|note| note.id == "answers");
            if !is_noted || saved(&stage).is_some() {
                continue;
            }
            lost += 1;
            stage.restart().await;
            if again.is_some() {
                stage.until_step(id, Step::Fix).await;
                stage.until_phase(id, Phase::Clean).await;
                assert_eq!(stage.world.truth().answered.len(), 1, "after {after}");
            } else {
                until_asked(&stage, id).await;
                assert_eq!(saved(&stage), None, "after {after}");
            }
        }
        assert!(lost > 0, "it never died in between");
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_is_saved_after_a_crash_before_anything_was_noted() {
    for settles in [rejects(WHY), Turn::fixes("+up")] {
        for after in 1..=12 {
            // It can die before the end of the review is saved.
            let turns = [finds_nothing(), settles.clone(), says("gone"), says("gone")];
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
            assert!(notes(&stage, id).iter().all(|note| note.id != "answers"));
            stage.restart().await;
            stage.until_phase(id, Phase::Clean).await;
            let is_there = said(&stage).is_some_and(|(_, by_agent)| by_agent);
            assert!(is_there, "after {after}");
            assert_eq!(stage.world.truth().answered.len(), 1, "after {after}");
        }
    }
}

/// Two comments in two threads.
fn two_comments() -> Plan {
    let mut plan = comments();
    let talk = plan.talk.as_mut().expect("a talk");
    let mut other = talk.threads[0].clone();
    other.id = crate::domain::ThreadId("r2".into());
    other.remarks[0].id = RemarkId("r2".into());
    other.remarks[0].text = "Forgets the tax.".into();
    talk.threads.push(other);
    plan
}

fn says_of_two(now: &str) -> Turn {
    let one = |number: u8| json!({ "number": number, "now": now, "line": null, "words": "No" });
    review("met", &json!([]), &json!([one(1), one(2)]))
}

/// Their wish is used up once it is fixed.
#[tokio::test(start_paused = true)]
async fn what_the_user_wanted_fixed_is_fixed_only_once() {
    let turns = [
        finds_nothing(),
        rejects(WHY),
        says("still_there"),
        Turn::fixes("+up"),
        says("gone"),
        Turn::builds("+blue"),
        says("gone"),
    ];
    let (stage, id) = office_in(comments(), turns).await;
    until_asked(&stage, id).await;
    let decided = stage.works.decide(id, comment(), Decision::Wants).await;
    assert_eq!(decided, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    let before = jobs(&stage).len();
    stage.wish(id, Wish::SendBack("Make it blue".into())).await;
    stage.until_step(id, Step::Push).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), before + 2, "one fix and one review");
    let fixed = fixed_in(pushed(&stage, id));
    assert_eq!(said(&stage), Some((fixed, true)));
}

/// They decide on the page of the work, and change their mind in the pull request.
#[tokio::test(start_paused = true)]
async fn the_newest_word_of_the_user_counts() {
    for decision in [leaves("Old reason"), Decision::Wants] {
        let turns = [
            finds_nothing(),
            rejects_all(WHY, 2),
            says_of_two("still_there"),
        ];
        let (stage, id) = office_in(two_comments(), turns).await;
        stage.until_held(id).await;
        let first = stage.works.decide(id, comment(), decision.clone()).await;
        assert_eq!(first, Ok(()));
        sleep(Duration::from_secs(600)).await;
        let newest = OwnAnswer {
            at: stage.world.time(),
            ..own(no("Newest reason"))
        };
        stage.world.truth().answers.insert(r1(), newest.clone());
        let before = jobs(&stage).len();
        sleep(Duration::from_secs(600)).await;
        let second = Open::Remark(RemarkId("r2".into()));
        let second = stage.works.decide(id, second, leaves("Fine")).await;
        assert_eq!(second, Ok(()));
        stage.until_phase(id, Phase::Clean).await;
        assert_eq!(saved(&stage), Some(newest), "{decision:?}");
        assert_eq!(jobs(&stage).len(), before, "{decision:?}");
    }
}

/// Without a new fix, the reason is always the old one.
#[tokio::test(start_paused = true)]
async fn the_same_reason_is_saved_again_for_a_new_text() {
    let (stage, id) = agreed([says("gone")]).await;
    edit(&stage, "Rounds down, really.", 9);
    stage.until_step(id, Step::Review).await;
    stage.until_phase(id, Phase::Clean).await;
    sleep(Duration::from_secs(60 * 60)).await;
    let work = stage.work(id);
    assert_eq!((work.phase, work.hold), (Phase::Clean, None));
    let now = saved(&stage).expect("an answer");
    assert_eq!((now.answer, now.edited), (no(WHY), Some(fixtures::at(9))));
}

/// The commit of the user is pushed by the work too, but nobody has said that it has the fix.
#[tokio::test(start_paused = true)]
async fn a_fix_that_the_user_takes_out_of_the_files_is_done_again() {
    for now in [finds_nothing(), says("still_there")] {
        let turns = [
            finds_nothing(),
            Turn::fixes("+up"),
            says("gone"),
            now,
            Turn::fixes("+again"),
            says("gone"),
        ];
        let (stage, id) = office_in(comments(), turns).await;
        stage.until_phase(id, Phase::Clean).await;
        stage.wish(id, Wish::TakeOver).await;
        let branch = stage.saved(id).work.branch;
        {
            let mut truth = stage.world.truth();
            let folder = truth.folders.get_mut(&branch).expect("a folder");
            folder.files = "start+form+mine".into();
        }
        assert_eq!(stage.works.hand_back(id).await, Ok(()));
        stage.until_step(id, Step::Push).await;
        stage.until_phase(id, Phase::Clean).await;
        let earlier = jobs(&stage)[5].data["earlier"][0].clone();
        assert_eq!(earlier["words"], "Rounds down.");
        assert_eq!(earlier["state"], "the writer says that it is fixed");
        let last = jobs(&stage)[7].data["earlier"].clone();
        assert_eq!(last.as_array().map(Vec::len), Some(1), "{last}");
        let fixed = fixed_in(pushed(&stage, id));
        assert_eq!(said(&stage), Some((fixed, true)));
        assert_eq!(jobs(&stage).len(), 8);
    }
}

/// Nobody has read the new text, so nobody can say that it is fixed.
#[tokio::test(start_paused = true)]
async fn a_fix_of_an_older_text_is_not_called_fixed_in_the_next_review() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+up"),
        says("gone"),
        Turn::fixes("+blue"),
        finds_nothing(),
        Turn::fixes("+tax"),
        says("gone"),
    ];
    let (stage, id) = office_in(comments(), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.wish(id, Wish::SendBack("Make it blue".into())).await;
    edit(&stage, "It forgets the tax.", 9);
    stage.until_step(id, Step::Push).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage)[6].data["earlier"], json!(null));
    assert_eq!(saved(&stage).expect("a fix").edited, Some(fixtures::at(9)));
}

/// The engine can die, or the note about it can't be saved for a while.
#[tokio::test(start_paused = true)]
async fn what_the_user_takes_back_after_a_crash_does_not_return() {
    let mut taken_back = 0;
    for after in 1..=25 {
        let turns = [finds_nothing(), rejects(WHY), says("gone"), says("gone")];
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
        if saved(&stage).is_none() {
            continue;
        }
        taken_back += 1;
        stage.world.truth().answers.clear();
        stage.restart().await;
        until_asked(&stage, id).await;
        assert_eq!(saved(&stage), None, "after {after}");
    }
    assert!(taken_back > 1);
}

/// It doesn't know which texts it has read.
#[tokio::test(start_paused = true)]
async fn a_review_of_an_older_version_settles_no_text_that_nobody_has_seen() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+up"),
        says("gone"),
        Turn::fixes("+tax"),
        says("gone"),
    ];
    let (mut stage, id) = office_in(comments(), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.damage("DELETE FROM findings WHERE json LIKE '%\"id\":\"answers\"%'");
    stage.damage("UPDATE findings SET json = json_remove(json, '$.json.texts')");
    stage.world.truth().answers.clear();
    edit(&stage, "It forgets the tax.", 9);
    stage.restart().await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(jobs(&stage).len(), 7);
    let fixed = fixed_in(pushed(&stage, id));
    assert_eq!(said(&stage), Some((fixed, true)));
}

async fn after_a_colleague_pushes(stage: &Stage, id: WorkId) -> WorkState {
    stage.wish(id, Wish::Sent(Told::default())).await;
    sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(stage.work(id).phase, Phase::WithTeam);
    {
        let mut truth = stage.world.truth();
        let branch = truth.remote.values_mut().next().expect("a branch");
        branch.sha = Sha("theirs".into());
    }
    sleep(Duration::from_secs(3 * 60 * 60)).await;
    stage.state(id)
}

/// The pull request shows them as settled too.
#[tokio::test(start_paused = true)]
async fn what_is_settled_is_no_question_after_a_commit_of_a_colleague() {
    let (stage, id) = office_in(comments(), [finds_nothing()]).await;
    let answer = own(no("On purpose"));
    stage.world.truth().answers.insert(r1(), answer);
    stage.until_phase(id, Phase::Clean).await;
    let work = after_a_colleague_pushes(&stage, id).await.saved.work;
    assert_eq!((work.phase, work.hold), (Phase::WithTeam, None));

    let turns = [finds_nothing(), Turn::fixes("+up"), says("gone")];
    let (stage, id) = office_in(comments(), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let before = saved(&stage);
    let work = after_a_colleague_pushes(&stage, id).await.saved.work;
    assert_eq!((work.phase, work.hold), (Phase::WithTeam, None));
    assert_eq!(
        saved(&stage),
        before,
        "it names the commit that was reviewed"
    );
}

/// A colleague has pushed before it was saved, and nobody has looked for the fix there.
#[tokio::test(start_paused = true)]
async fn a_fix_is_not_saved_for_the_commit_of_a_colleague() {
    let turns = [finds_nothing(), Turn::fixes("+up"), says("gone")];
    let (stage, id) = office_in(comments(), turns).await;
    let is_asked = |_: &WorkState| jobs(&stage).len() == 5;
    stage.until(id, "the last review", is_asked).await;
    {
        let mut truth = stage.world.truth();
        let branch = truth.remote.values_mut().next().expect("a branch");
        branch.sha = Sha("theirs".into());
    }
    sleep(Duration::from_secs(3 * 60 * 60)).await;
    assert_ne!(stage.work(id).phase, Phase::Clean);
    assert_eq!(saved(&stage), None);
}

/// Settled comments would look open.
#[tokio::test(start_paused = true)]
async fn the_user_is_not_asked_while_nobody_can_read_what_was_found() {
    let (stage, id) = office_in(comments(), [finds_nothing()]).await;
    let answer = own(no("On purpose"));
    stage.world.truth().answers.insert(r1(), answer);
    stage.until_phase(id, Phase::Clean).await;
    stage.damage("ALTER TABLE findings RENAME TO away");
    let work = after_a_colleague_pushes(&stage, id).await.saved.work;
    assert_eq!((work.phase, work.hold), (Phase::WithTeam, None));
}

/// Sends a settled fix back for something else, and waits until the new commit is reviewed.
async fn until_next_review(stage: &Stage, id: WorkId) {
    stage.until_phase(id, Phase::Clean).await;
    stage.wish(id, Wish::SendBack("Make it blue".into())).await;
    let is_asked = |_: &WorkState| jobs(stage).len() == 7;
    stage.until(id, "the next review", is_asked).await;
}

/// The reviewer only confirms what was there, and that is gone.
#[tokio::test(start_paused = true)]
async fn a_fix_that_the_user_takes_back_during_the_next_review_does_not_return() {
    let turns = [
        finds_nothing(),
        Turn::fixes("+up"),
        says("gone"),
        Turn::fixes("+blue"),
        says("gone"),
        Turn::fixes("+again"),
        says("gone"),
    ];
    let (stage, id) = office_in(comments(), turns).await;
    until_next_review(&stage, id).await;
    let before = pushed(&stage, id);
    stage.world.truth().answers.clear();
    stage.until_step(id, Step::Fix).await;
    assert_eq!(saved(&stage), None);
    stage.until_phase(id, Phase::Clean).await;
    let now = pushed(&stage, id);
    assert_ne!(now, before);
    assert_eq!(said(&stage), Some((fixed_in(now), true)));
}

/// What the review was about is still known after a restart.
#[tokio::test(start_paused = true)]
async fn a_fix_that_the_user_takes_back_after_a_crash_does_not_return() {
    let mut reviewed = 0;
    for after in 1..=25 {
        let turns = [
            finds_nothing(),
            Turn::fixes("+up"),
            says("gone"),
            Turn::fixes("+blue"),
            says("gone"),
            Turn::fixes("+again"),
            says("gone"),
        ];
        let (mut stage, id) = office_in(comments(), turns).await;
        until_next_review(&stage, id).await;
        sleep(LONG / 2).await;
        let world = &stage.world;
        world.die_at(Some(world.points() + after));
        tokio::select! {
            () = stage.until_phase(id, Phase::Clean) => {}
            () = stage.world.died.notified() => {}
        }
        stage.world.die_at(None);
        // Otherwise the comment is just open for the review that follows.
        let commit = pushed(&stage, id).0;
        let notes = notes(&stage, id);
        let review = notes.iter().find(|note| note.id == "review");
        if review.expect("a review").json["commit"] != json!(commit) {
            continue;
        }
        reviewed += 1;
        stage.world.truth().answers.clear();
        stage.restart().await;
        stage.until_step(id, Step::Fix).await;
        assert_eq!(saved(&stage), None, "after {after}");
    }
    assert!(reviewed > 1);
}

/// Nobody has to fix it once more: the older answer is still there.
#[tokio::test(start_paused = true)]
async fn a_confirmed_fix_is_saved_whenever_the_engine_dies() {
    for after in 1..=25 {
        let turns = [
            finds_nothing(),
            Turn::fixes("+up"),
            says("gone"),
            Turn::fixes("+blue"),
            says("gone"),
            says("gone"),
        ];
        let (mut stage, id) = office_in(comments(), turns).await;
        until_next_review(&stage, id).await;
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
        let fixed = fixed_in(pushed(&stage, id));
        assert_eq!(said(&stage), Some((fixed, true)), "after {after}");
        assert_eq!(stage.world.truth().answered.len(), 2, "after {after}");
    }
}
