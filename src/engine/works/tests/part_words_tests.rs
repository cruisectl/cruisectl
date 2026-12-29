//! What agents hear about a part of a change that was split.

use serde_json::json;

use super::agreed_tests::{AMEX, VISA, YEN, by_user, note_of, save, texts};
use super::proof_tests::{clean, with_test};
use super::review_tests::{finds_nothing, jobs};
use super::*;
use crate::agent::StepJob;
use crate::domain::agreed::{Agreed, State};
use crate::domain::proof::CriterionId;
use crate::store::PartTask;

const TITLE: &str = "Take Amex cards";
const REST: &str = "Pay in yen";

fn task() -> PartTask {
    PartTask {
        whole: Sha("a11".into()),
        titles: vec![TITLE.into(), REST.into()],
        words: "Adds Amex to the form.".into(),
        criteria: vec![AMEX.into()],
        shared: vec!["src/pay.rs".into()],
        files: vec!["src/pay.rs".into()],
        conflicts: Vec::new(),
        missing: Vec::new(),
    }
}

/// A finished work on a story with two criteria, whose change was split.
async fn split() -> (Stage, WorkId) {
    let (stage, first) = clean(with_test()).await;
    let team = stage.team.as_ref().expect("a team");
    team.change_story(|story| story.criteria = texts(&[VISA, AMEX]));
    stage.wish(first, Wish::Split(2)).await;
    (stage, first)
}

async fn add(stage: &Stage, split: WorkId, task: Option<PartTask>) -> WorkId {
    let new = new_work(1);
    let part = NewWork {
        branch: "feat/pay-1-part-1".into(),
        part: Some(PartOf {
            split,
            number: 1,
            of: 2,
        }),
        beside: Beside {
            part: task.map(Box::new),
            ..new.beside
        },
        ..new
    };
    stage.works.add(part).await.expect("a part")
}

fn two_after(stage: &Stage, before: usize) -> [StepJob; 2] {
    let its = <[StepJob; 2]>::try_from(jobs(stage).split_off(before));
    its.ok().expect("two jobs")
}

/// The jobs of those that built and reviewed the part.
async fn told(task: PartTask) -> (Stage, WorkId, [StepJob; 2]) {
    let (stage, first) = split().await;
    let before = jobs(&stage).len();
    let turns = [Turn::builds("+amex"), finds_nothing()];
    stage.team.as_ref().expect("a team").add_turns(turns);
    let id = add(&stage, first, Some(task)).await;
    stage.until_phase(id, Phase::Clean).await;
    let its = two_after(&stage, before);
    (stage, id, its)
}

#[tokio::test(start_paused = true)]
async fn an_agent_hears_which_part_it_builds() {
    let (_stage, _, [build, _]) = told(task()).await;

    let expected = json!({
        "number": 1,
        "of": 2,
        "titles": [TITLE, REST],
        "words": "Adds Amex to the form.",
        "criteria": [AMEX],
        "shared": ["src/pay.rs"],
        "conflicts": [],
        "missing": [],
        "whole": "a11",
    });
    assert_eq!(build.data["part"], expected);
    assert_eq!(build.rights, Rights::Write);
    for words in ["- `part`: ", "Build nothing new", "only to read"] {
        assert!(build.instructions.contains(words), "{words}");
    }
    // That would be the order for everything.
    assert!(!build.instructions.contains("Build the whole story"));
    for from_outside in [TITLE, AMEX, "a11", "src/pay.rs"] {
        assert!(!build.instructions.contains(from_outside), "{from_outside}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_reviewer_does_not_miss_what_a_later_part_brings() {
    let (_stage, _, [_, review]) = told(task()).await;

    assert_eq!(
        review.data["criteria"],
        json!([{ "number": 1, "text": AMEX }])
    );
    assert_eq!(review.data["part"]["titles"], json!([TITLE, REST]));
    // It may only read its own copy, and the whole change says nothing about this one.
    assert_eq!(review.data["part"].get("whole"), None);
    for words in ["- `part`: ", "is no finding"] {
        assert!(review.instructions.contains(words), "{words}");
    }
}

/// Without a split, nobody hears of parts.
#[tokio::test(start_paused = true)]
async fn a_whole_story_has_no_part() {
    let (stage, _) = split().await;
    for job in jobs(&stage) {
        assert_eq!(job.data.get("part"), None);
        assert!(!job.instructions.contains("`part`"));
    }
}

/// They were settled for all of the story, partly by the user.
#[tokio::test(start_paused = true)]
async fn a_part_has_the_plan_and_the_checks_of_the_whole_story() {
    let (stage, first) = split().await;
    let states: [(&str, State); 2] = [(VISA, by_user("The Visa")), (AMEX, by_user("The Amex"))];
    let points = states.map(|(criterion, state)| json!({ "criterion": criterion, "state": state }));
    let list = json!({ "points": points, "gone": [] });
    save(
        &stage,
        first,
        note_of(&serde_json::from_value::<Agreed>(list).expect("a list")),
    );
    let before = jobs(&stage).len();
    let turns = [Turn::builds("+amex"), finds_nothing()];
    stage.team.as_ref().expect("a team").add_turns(turns);
    let id = add(&stage, first, Some(task())).await;
    stage.until_phase(id, Phase::Clean).await;

    let [build, review] = two_after(&stage, before);
    let check = json!({ "kind": "look", "what": "The Amex", "path": null });
    assert_eq!(
        build.data["agreed"],
        json!([{ "criterion": AMEX, "check": check }])
    );
    let plan = build.data["plan"].as_str().expect("a plan");
    assert!(plan.contains("Add a form"), "{plan}");
    assert!(build.instructions.contains("the plan for the whole story"));
    assert_eq!(
        review.data["planned"],
        json!([{ "number": 1, "check": check }])
    );
}

/// Everybody has said what they wanted, so nobody is asked again about a part of it.
#[tokio::test(start_paused = true)]
async fn a_part_is_built_also_without_a_check() {
    let (stage, first) = split().await;
    let points = [VISA, AMEX].map(|text| json!({ "criterion": text, "state": "NotProposed" }));
    let list = json!({ "points": points, "gone": [] });
    save(
        &stage,
        first,
        note_of(&serde_json::from_value::<Agreed>(list).expect("a list")),
    );
    let before = jobs(&stage).len();
    let turns = [Turn::builds("+amex"), finds_nothing()];
    stage.team.as_ref().expect("a team").add_turns(turns);
    let task = PartTask {
        criteria: texts(&[VISA, AMEX]),
        ..task()
    };
    let id = add(&stage, first, Some(task)).await;
    stage
        .until(id, "pushed", |state| state.saved.work.pushed.is_some())
        .await;

    let build = &jobs(&stage)[before];
    assert_eq!(build.data.get("agreed"), None);
    assert_eq!(build.rights, Rights::Write);
}

/// Somebody can have damaged the list. Then the part is built without it, and hears so.
#[tokio::test(start_paused = true)]
async fn a_list_of_checks_that_can_not_be_read_is_named() {
    for is_newer in [true, false] {
        list_is_named(is_newer).await;
    }
}

async fn list_is_named(is_newer: bool) {
    let (stage, first) = split().await;
    let newer = Note {
        version: 2,
        ..note_of(&Agreed::default())
    };
    save(&stage, first, newer);
    if !is_newer {
        stage.damage("UPDATE proofs SET json = '{' WHERE id = 'agreed-checks'");
    }
    let before = jobs(&stage).len();
    let turns = [Turn::builds("+amex"), finds_nothing()];
    stage.team.as_ref().expect("a team").add_turns(turns);
    let id = add(&stage, first, Some(task())).await;
    stage.until_phase(id, Phase::Clean).await;

    let left_out = &jobs(&stage)[before].data["left_out"];
    let expected = "how the criteria will be checked, which can't be read any more";
    assert_eq!(*left_out, json!([expected]));
}

/// An agent would build everything again, or a reviewer would miss all other parts.
#[tokio::test(start_paused = true)]
async fn a_part_that_nobody_knows_is_a_question() {
    let (stage, first) = split().await;
    let before = jobs(&stage).len();
    let id = add(&stage, first, None).await;

    let hold = stage.until_held(id).await;

    let why = "nobody knows any more what belongs to this part";
    assert!(format!("{hold:?}").contains(why), "{hold:?}");
    assert_eq!(jobs(&stage).len(), before);
    let criteria = stage.words().criteria(&stage.saved(id)).await;
    assert!(criteria.expect_err("nobody knows").contains(why));
}

/// The story is what counts. The work that was split meets what is new in it.
#[tokio::test(start_paused = true)]
async fn a_part_meets_only_what_the_story_still_asks_for() {
    let task = PartTask {
        criteria: texts(&[YEN, AMEX]),
        ..task()
    };
    let (stage, id, [build, review]) = told(task).await;

    assert_eq!(build.data["part"]["criteria"], json!([AMEX]));
    assert_eq!(
        review.data["criteria"],
        json!([{ "number": 1, "text": AMEX }])
    );
    let criteria = stage.words().criteria(&stage.saved(id)).await;
    assert_eq!(criteria, Ok(texts(&[AMEX])));
}

/// What a later part brings would look like something that is missing.
#[tokio::test(start_paused = true)]
async fn people_read_only_about_the_criteria_of_the_part() {
    let (stage, id, _) = told(task()).await;

    let work = stage.work(id);
    assert_eq!(work.described_criteria, Some(vec![CriterionId::of(AMEX)]));
    let truth = stage.world.truth();
    let pr = truth.prs.iter().find(|pr| Some(&pr.id) == work.pr.as_ref());
    let text = pr.expect("its pull request").part.clone().expect("a text");
    assert!(
        !text.contains(VISA) && !text.contains("Criterion 2"),
        "{text}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_fix_of_a_part_stays_in_it() {
    let (stage, id, _) = told(task()).await;
    let before = jobs(&stage).len();
    let turns = [Turn::builds("+less"), finds_nothing()];
    stage.team.as_ref().expect("a team").add_turns(turns);

    stage.wish(id, Wish::SendBack("Say less".into())).await;
    stage
        .until(id, "asked", |_| jobs(&stage).len() > before)
        .await;

    let fix = &jobs(&stage)[before];
    assert_eq!(fix.data["part"]["criteria"], json!([AMEX]));
    assert!(fix.instructions.contains("- `part`: "));
}
