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
    let full = "cruisectl is still waiting for earlier requests to GitHub";
    for error in [PortError::Offline, PortError::NotSent(full.into())] {
        stage.world.truth().plan.bad_repo = Some(error);

        let known = facts(&stage, &saved).await;

        assert_eq!(known.evidence.changed_checks, [WORKFLOW]);
        let gap = Gap::SourceFailed("the main branch of the repo".into());
        assert_eq!(known.evidence.gaps, [gap]);
    }

    // Whoever may not read it won't be able to in a moment either.
    {
        let mut truth = stage.world.truth();
        truth.plan.bad_repo = None;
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
        truth.plan.bad_repo = Some(PortError::Offline);
    }

    let known = facts(&stage, &stage.saved(id)).await;

    assert_eq!(known.evidence.gaps, []);
}

fn weakens() -> Plan {
    Plan {
        weakened: Some("w1".into()),
        ..Plan::default()
    }
}

/// Somebody commits something in the work folder.
fn commit_by_hand(stage: &Stage) {
    let mut truth = stage.world.truth();
    let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
    let newest = folder.commits.last().expect("a commit");
    let commit = world::Commit {
        sha: Sha("by hand".into()),
        parents: vec![newest.sha.clone()],
        files: "other".into(),
    };
    folder.commits.push(commit);
}

/// Otherwise the list would be about that commit, and the older one is pushed later.
#[tokio::test(start_paused = true)]
async fn nothing_is_known_about_a_commit_under_another_one() {
    let (stage, ids) = Stage::with(weakens(), settings(), 1).await;
    stage.until_step(ids[0], Step::Inspect).await;
    commit_by_hand(&stage);

    let hold = stage.until_held(ids[0]).await;

    let text = hold.to_string();
    assert!(text.contains("the branch has other commits"), "{text}");
    assert_eq!(stage.saved(ids[0]).beside.weakened, None);
    assert!(stage.world.truth().remote.is_empty(), "it is pushed unseen");

    // The work looks again once that commit is gone.
    {
        let mut truth = stage.world.truth();
        let folder = truth.folders.get_mut("feat/pay-1").expect("a folder");
        folder.commits.pop();
    }
    stage.wish(ids[0], Wish::Go).await;
    let hold = stage.until_held(ids[0]).await;
    assert_eq!(hold, Hold::Weakened(vec![WeakId("w1".into())]));
}

/// A list that got lost is made again before the text of the pull request.
#[tokio::test(start_paused = true)]
async fn a_new_list_is_about_the_pushed_commit() {
    for is_moved in [false, true] {
        let (mut stage, ids) = Stage::with(weakens(), settings(), 1).await;
        stage.until_held(ids[0]).await;
        accept(&stage, ids[0]).await;
        stage.until_step(ids[0], Step::Open).await;
        stage.kill();
        stage.damage("UPDATE works SET beside = json_remove(beside, '$.weakened')");
        if is_moved {
            commit_by_hand(&stage);
        }
        stage.start().await;

        let is_open = |state: &WorkState| state.saved.work.pr.is_some();
        stage.until(ids[0], "open", is_open).await;

        let is_known = stage.saved(ids[0]).beside.weakened.is_some();
        assert_eq!(is_known, !is_moved);
    }
}
