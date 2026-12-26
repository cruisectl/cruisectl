//! A pull request that changes what is checked, after the look before its push.

use super::review_tests::{finds_nothing, office_in};
use super::*;
use crate::domain::Gap;

const WORKFLOW: &str = ".github/workflows/ci.yml";

fn changed() -> Gap {
    Gap::ChecksChanged(WORKFLOW.into())
}

fn plan(weakened: Option<&str>) -> Plan {
    Plan {
        message: Some("PAY-1 Pay by card".into()),
        changed_checks: vec![WORKFLOW.into()],
        weakened: weakened.map(Into::into),
        ..Plan::default()
    }
}

async fn accept(stage: &Stage, id: WorkId) {
    let checks = vec![WeakId("w1".into())];
    let accepted = stage.works.accept(id, checks, "It was a bad test.").await;
    assert_eq!(accepted, Ok(()));
}

/// A work that is clean, with a weakened check that the user has accepted.
async fn clean() -> (Stage, WorkId) {
    let (stage, id) = office_in(plan(Some("w1")), [finds_nothing()]).await;
    stage.until_held(id).await;
    accept(&stage, id).await;
    stage.until_phase(id, Phase::Clean).await;
    (stage, id)
}

async fn facts(stage: &Stage, saved: &SavedWork) -> Facts {
    stage.words().facts(&*stage.world, saved).await
}

/// The user has said why it is fine, so nothing asks them about the same change again.
#[tokio::test(start_paused = true)]
async fn an_accepted_change_of_the_checks_is_asked_about_once() {
    let (stage, id) = clean().await;

    let known = facts(&stage, &stage.saved(id)).await;

    assert_eq!(known.weakened, []);
    assert_eq!(known.evidence.changed_checks, Vec::<String>::new());
    let (pr, judged) = stage.state(id).judged().expect("a judgment");
    assert_eq!(Some(pr), stage.work(id).pr);
    assert_eq!(Some(judged.head), stage.work(id).pushed);
    assert_eq!(judged.open, []);
}

/// Such as a new comment in a workflow.
#[tokio::test(start_paused = true)]
async fn a_harmless_change_of_the_checks_asks_nothing() {
    let (stage, id) = office_in(plan(None), [finds_nothing()]).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(stage.saved(id).beside.weakened, Some(Vec::new()));
}

#[tokio::test(start_paused = true)]
async fn a_pushed_check_without_a_reason_is_weakened() {
    let (stage, id) = clean().await;
    let mut saved = stage.saved(id);
    saved.beside.weakened.as_mut().expect("checks")[0].agreed = None;

    let known = facts(&stage, &saved).await;

    assert_eq!(known.weakened, [WeakId("w1".into())]);
    let state = WorkState {
        saved,
        ..stage.state(id)
    };
    let (_, judged) = state.judged().expect("a judgment");
    assert_eq!(judged.open, [WeakId("w1".into())]);
}

/// The newest look can be about a commit that GitHub doesn't have, or nobody knows it.
#[tokio::test(start_paused = true)]
async fn without_a_look_at_the_pushed_commit_the_change_stays_a_doubt() {
    type Change = fn(&mut SavedWork);

    let (stage, id) = clean().await;
    let cases: [(&str, Change); 4] = [
        ("a newer commit is here", |saved| {
            saved.work.head = Some(Sha("newer".into()));
        }),
        ("nobody knows the newest commit", |saved| {
            saved.work.head = None;
        }),
        ("the list got lost", |saved| saved.beside.weakened = None),
        ("somebody else has pushed", |saved| {
            let other = Some(Sha("other".into()));
            (saved.work.head, saved.work.pushed) = (other.clone(), other);
        }),
    ];
    for (case, change) in cases {
        let mut saved = stage.saved(id);
        // It doesn't count for what isn't known.
        saved.beside.weakened.as_mut().expect("checks")[0].agreed = None;
        change(&mut saved);

        let known = facts(&stage, &saved).await;

        assert_eq!(known.evidence.changed_checks, [WORKFLOW], "{case}");
        assert_eq!(known.weakened, [], "{case}");
    }
    let mut unpushed = stage.state(id);
    unpushed.saved.work.pushed = None;
    unpushed.saved.work.head = None;
    assert_eq!(unpushed.judged(), None);
}

/// It was compared with the main branch only.
#[tokio::test(start_paused = true)]
async fn a_pull_request_into_another_branch_asks_about_its_files() {
    let (stage, id) = office_in(
        Plan {
            has_other_base: true,
            ..plan(None)
        },
        [finds_nothing()],
    )
    .await;

    let hold = stage.until_held(id).await;

    assert_eq!(hold, Hold::Needs(Need::Unproven(vec![changed()])));
}

/// It is no question for the user while GitHub is only away for a moment.
#[tokio::test(start_paused = true)]
async fn while_nobody_can_read_the_main_branch_it_waits() {
    let (stage, id) = clean().await;
    let saved = stage.saved(id);
    stage.world.truth().plan.loses_repo = true;

    let known = facts(&stage, &saved).await;

    assert_eq!(known.evidence.changed_checks, [WORKFLOW]);
    let gap = Gap::SourceFailed("the main branch of the repo".into());
    assert_eq!(known.evidence.gaps, [gap]);

    // Whoever may not read it won't be able to in a moment either.
    {
        let mut truth = stage.world.truth();
        truth.plan.loses_repo = false;
        truth.plan.hides_repo = true;
    }
    let known = facts(&stage, &saved).await;
    assert_eq!(known.evidence.changed_checks, [WORKFLOW]);
    assert_eq!(known.evidence.gaps, []);
}

/// It takes a request, and most pull requests don't need it.
#[tokio::test(start_paused = true)]
async fn the_main_branch_is_only_read_if_the_checks_have_changed() {
    let (stage, id) = clean().await;
    {
        let mut truth = stage.world.truth();
        truth.plan.changed_checks.clear();
        truth.plan.loses_repo = true;
    }

    let known = facts(&stage, &stage.saved(id)).await;

    assert_eq!(known.evidence.gaps, []);
}
