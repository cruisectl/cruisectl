//! Several works on one story, since one of them was split.

use super::*;
use crate::store::PartTask;

/// A work of this story that is clean, and that was split into so many.
async fn split(of: u8) -> (Stage, WorkId) {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    stage.wish(ids[0], Wish::Split(of)).await;
    (stage, ids[0])
}

fn part(split: WorkId, number: u8) -> NewWork {
    NewWork {
        branch: format!("feat/pay-1-part-{number}"),
        part: Some(PartOf {
            split,
            number,
            of: 3,
        }),
        beside: Beside {
            part: Some(Box::new(task())),
            ..new_work(1).beside
        },
        ..new_work(1)
    }
}

fn task() -> PartTask {
    PartTask {
        whole: Sha("a11".into()),
        titles: vec!["The form".into(), "The card".into(), "Yen".into()],
        words: "Adds the form.".into(),
        criteria: Vec::new(),
        shared: Vec::new(),
        files: vec!["form.rs".into()],
        conflicts: Vec::new(),
        missing: Vec::new(),
    }
}

fn why(state: &WorkState) -> Option<Why> {
    state.saved.work.wait.map(|wait| wait.why)
}

async fn until_waits_for(stage: &Stage, id: WorkId, number: u8) {
    let expected = Some(Why::Part { number, of: 3 });
    stage
        .until(id, "at the next part", |state| why(state) == expected)
        .await;
}

fn merge(stage: &Stage, id: WorkId) {
    let pr = stage.work(id).pr.expect("a pull request");
    let mut truth = stage.world.truth();
    let its = truth.prs.iter_mut().find(|its| its.id == pr);
    its.expect("it is on GitHub").state = State::Merged(fixtures::at(1));
}

#[tokio::test(start_paused = true)]
async fn a_story_has_a_second_work_only_as_a_part() {
    let (stage, first) = split(3).await;
    let elsewhere = |new: NewWork| NewWork {
        branch: "feat/other".into(),
        ..new
    };
    let taken = "PAY-1 is with an agent already. Finish or drop that first.";
    let second = stage.works.add(elsewhere(new_work(1))).await;
    assert_eq!(second, Err(taken.into()));

    let not_wanted = "Nobody waits for this part of PAY-1. Look at the work that was split.";
    let nobody = WorkId(Uuid::nil());
    let of_other_repo = NewWork {
        repo: "shop/checkout".into(),
        ..part(first, 1)
    };
    let of_other_story = NewWork {
        story: fixtures::key("PAY-2"),
        ..part(first, 1)
    };
    let of_nobody = stage.works.add(part(nobody, 1)).await;
    assert_eq!(of_nobody, Err(taken.into()));
    for new in [part(first, 3), part(first, 2), of_other_repo] {
        assert_eq!(stage.works.add(new).await, Err(not_wanted.into()));
    }
    let not_wanted = not_wanted.replace("PAY-1", "PAY-2");
    assert_eq!(stage.works.add(of_other_story).await, Err(not_wanted));

    // GitHub doesn't care how the name of a repo is written.
    let new = NewWork {
        repo: new_work(1).repo.to_uppercase(),
        ..part(first, 1)
    };
    let id = stage.works.add(new).await.expect("a part");
    assert_eq!(stage.work(id).part, part(first, 1).part);
    let twice = stage.works.add(elsewhere(part(first, 1))).await;
    assert_eq!(twice, Err(taken.into()));
    let next = stage.works.add(part(first, 2)).await;
    assert_eq!(next, Err(taken.into()), "one after the other");
    let third = stage.works.add(elsewhere(new_work(1))).await;
    assert_eq!(third, Err(taken.into()));
}

/// The whole way of each part is the usual one.
#[tokio::test(start_paused = true)]
async fn the_split_work_hears_of_each_part_and_goes_on_after_the_last() {
    let (stage, first) = split(3).await;
    for number in [1, 2] {
        until_waits_for(&stage, first, number).await;
        let id = stage.works.add(part(first, number)).await.expect("a part");
        stage.until_phase(id, Phase::Clean).await;
        merge(&stage, id);
        stage.until_phase(id, Phase::Merged).await;
    }
    stage.until_phase(first, Phase::Clean).await;
    let states = stage.work(first).parts.into_iter().map(|part| part.state);
    assert_eq!(states.collect::<Vec<_>>(), [PartState::Merged; 2]);
}

/// The engine can end between the two, and nothing tells the end of a part twice.
#[tokio::test(start_paused = true)]
async fn an_end_that_nobody_heard_is_told_after_a_restart() {
    let (mut stage, first) = split(3).await;
    let id = stage.works.add(part(first, 1)).await.expect("a part");
    stage.wish(id, Wish::Drop).await;
    let saved = "UPDATE works SET work = json_set(work, '$.parts[0].state', 'Open', \
        '$.hold', NULL) WHERE json_extract(work, '$.parts') IS NOT NULL";
    stage.until_held(first).await;
    stage.works.close().await;
    stage.damage(saved);

    stage.restart().await;

    let asked = Hold::Needs(Need::PartDropped { number: 1, of: 3 });
    assert_eq!(stage.until_held(first).await, asked);
    stage.wish(first, Wish::Go).await;
    until_waits_for(&stage, first, 2).await;
    sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(stage.work(first).hold, None);
}

/// The user has said yes to the parts, and people would read all of it at once.
#[tokio::test(start_paused = true)]
async fn a_split_work_does_not_go_to_the_team() {
    let (stage, first) = split(2).await;
    let error = stage.works.stand_still(first).await;
    let expected = "This work was split, so its parts go to the team first. Nothing was sent.";
    assert_eq!(error, Err(expected.into()));
}

fn anew(new: NewWork) -> NewWork {
    NewWork {
        branch: format!("{}-anew", new.branch),
        ..new
    }
}

async fn until_known(stage: &Stage, split: WorkId, part: WorkId) {
    let knows = |state: &WorkState| state.saved.work.parts[0].work == Some(part);
    stage.until(split, "aware of its part", knows).await;
}

/// The rest would go on beside the second one, since it hears only of the end of the first.
#[tokio::test(start_paused = true)]
async fn a_part_does_not_begin_a_second_time() {
    let (stage, first) = split(3).await;
    let id = stage.works.add(part(first, 1)).await.expect("a part");
    stage.wish(id, Wish::Drop).await;
    let not_wanted = "Nobody waits for this part of PAY-1. Look at the work that was split.";

    let at_once = stage.works.add(anew(part(first, 1))).await;
    stage.until_held(first).await;
    let while_it_asks = stage.works.add(anew(part(first, 1))).await;
    let next = stage.works.add(part(first, 2)).await;
    stage.wish(first, Wish::Go).await;
    let later = stage.works.add(anew(part(first, 1))).await;

    for answer in [at_once, while_it_asks, next, later] {
        assert_eq!(answer, Err(not_wanted.into()));
    }
    stage
        .works
        .add(part(first, 2))
        .await
        .expect("the next part");
}

/// Its end is known only as long as it is there.
#[tokio::test(start_paused = true)]
async fn a_part_is_not_forgotten_before_its_end_was_heard() {
    let (mut stage, first) = split(3).await;
    let id = stage.works.add(part(first, 1)).await.expect("a part");
    until_known(&stage, first, id).await;
    // A mistake of ours ends the driver of the work that was split.
    stage.world.truth().plan.mistake = Some(first);
    let is_stuck = |state: &WorkState| state.trouble.as_deref() == Some(MISTAKE);
    stage.until(first, "in trouble", is_stuck).await;
    stage.wish(id, Wish::Drop).await;
    stage.until_phase(id, Phase::Dropped).await;

    let since = stage.work(id).since;
    let error = stage.works.forget(id, since, None).await;
    let error = error.expect_err("nobody has heard of it");
    assert!(error.contains("hasn't heard yet"), "{error}");
    sleep(Duration::from_secs(31 * 24 * 60 * 60)).await;
    assert_eq!(stage.work(id).phase, Phase::Dropped);

    stage.world.truth().plan.mistake = None;
    stage.restart().await;
    let asked = Hold::Needs(Need::PartDropped { number: 1, of: 3 });
    assert_eq!(stage.until_held(first).await, asked);
    let forgotten = stage.works.forget(id, since, None).await;
    // The old ones are also forgotten by themselves, once nobody waits for them.
    assert!(
        forgotten.is_ok() || forgotten == Err(GONE.into()),
        "{forgotten:?}"
    );
}

/// It saves only what it knows, so the part doesn't say any more whose part it is.
#[tokio::test(start_paused = true)]
async fn a_part_that_an_older_version_has_saved_is_still_a_part() {
    let (mut stage, first) = split(3).await;
    let id = stage.works.add(part(first, 1)).await.expect("a part");
    until_known(&stage, first, id).await;
    stage.until_phase(id, Phase::Clean).await;
    stage.works.close().await;
    stage.damage(
        "UPDATE works SET work = json_remove(work, '$.part') \
         WHERE json_extract(work, '$.part') IS NOT NULL",
    );
    stage.restart().await;
    assert_eq!(stage.work(id).part, None);

    merge(&stage, id);

    until_waits_for(&stage, first, 2).await;
    assert_eq!(stage.work(first).parts[0].state, PartState::Merged);
}

#[tokio::test(start_paused = true)]
async fn a_part_that_is_not_there_any_more_is_a_question() {
    let (mut stage, first) = split(3).await;
    let id = stage.works.add(part(first, 1)).await.expect("a part");
    until_known(&stage, first, id).await;
    stage.works.close().await;
    stage.damage("DELETE FROM works WHERE json_extract(work, '$.part') IS NOT NULL");

    stage.restart().await;

    let asked = Hold::Needs(Need::PartGone { number: 1, of: 3 });
    assert_eq!(stage.until_held(first).await, asked);
    stage.wish(first, Wish::Go).await;
    until_waits_for(&stage, first, 2).await;
    stage
        .works
        .add(part(first, 2))
        .await
        .expect("the next part");
}

/// The window can say nothing about parts that it never gets.
#[tokio::test(start_paused = true)]
async fn the_window_gets_the_parts_and_no_wait_while_it_is_paused() {
    let (stage, first) = split(3).await;
    let id = stage.works.add(part(first, 1)).await.expect("a part");
    until_known(&stage, first, id).await;
    let view = |id| crate::engine::hosting::seen(stage.state(id), &[], false);

    assert_eq!(view(first).parts, stage.work(first).parts);
    assert_eq!(view(first).parts.len(), 2);
    assert_eq!(view(id).part, part(first, 1).part);
    assert!(view(first).waits_for(&view(id)));

    let waits = Some(Why::Part { number: 1, of: 3 });
    assert_eq!(view(first).wait.map(|wait| wait.why), waits);
    stage.wish(first, Wish::Pause).await;
    assert_eq!(why(&stage.state(first)), waits);
    assert_eq!(view(first).wait, None);
}
