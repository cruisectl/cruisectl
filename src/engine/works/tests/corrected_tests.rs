//! What people still did to a pull request that was called clean.

use super::fix_tests::{remark, remarked};
use super::hand_back_tests::{commit_by_hand, hand_back, take_over};
use super::review_tests::{finds_nothing, office_in, plan};
use super::*;

const BRANCH: &str = "feat/pay-1";

fn known(commits: u32, conversations: u32, is_all: bool) -> Corrected {
    Corrected::Known {
        commits,
        conversations,
        is_all,
    }
}

/// A work whose facts are read from GitHub, once it is clean for the first time.
async fn clean(turns: impl IntoIterator<Item = Turn>) -> (Stage, WorkId) {
    let turns = [finds_nothing()].into_iter().chain(turns);
    let (stage, id) = office_in(plan(), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    (stage, id)
}

fn corrected(stage: &Stage, id: WorkId) -> Corrected {
    stage.record(id).expect("a record").corrected
}

fn clean_point(stage: &Stage, id: WorkId) -> Option<CleanPoint> {
    stage.saved(id).beside.clean
}

/// GitHub lists what is in the folder, and what a colleague has added to it.
fn show_commits(stage: &Stage, theirs: Option<&Commit>) {
    let mut truth = stage.world.truth();
    let ours = truth.folders[BRANCH].commits.clone();
    let commits = ours.iter().chain(theirs).map(|commit| PrCommit {
        sha: commit.sha.clone(),
        parents: commit.parents.clone(),
        is_by_bot: false,
    });
    truth.plan.commits = Some(PrCommits {
        commits: commits.collect(),
        is_all: true,
    });
}

/// A colleague pushes a commit to the branch.
fn push_theirs(stage: &Stage) -> Commit {
    let mut truth = stage.world.truth();
    let remote = truth.remote.get_mut(BRANCH).expect("a branch");
    let theirs = Commit {
        sha: Sha("theirs".into()),
        parents: vec![remote.sha.clone()],
        files: format!("{}+theirs", remote.files),
    };
    *remote = theirs.clone();
    theirs
}

/// A colleague writes this about a line, a minute from now.
fn comment(stage: &Stage) {
    let at = stage.world.time() + SignedDuration::from_mins(1);
    let mut talk = remarked("Rounds down.").talk.expect("a talk");
    talk.threads[0].remarks = vec![crate::domain::Remark {
        author: Person {
            id: "102".into(),
            name: "lena".into(),
        },
        from_ai: false,
        is_bot: false,
        at,
        sent: Some(at),
        ..remark("r1", "Rounds down.")
    }];
    stage.world.truth().plan.talk = Some(talk);
}

async fn merge(stage: &Stage, id: WorkId) {
    stage.world.truth().prs[0].state = State::Merged(fixtures::at(1));
    stage.until_phase(id, Phase::Merged).await;
}

#[tokio::test(start_paused = true)]
async fn a_pull_request_that_nobody_changed_needed_no_correction() {
    let (stage, id) = clean([]).await;
    let point = clean_point(&stage, id).expect("a point");
    let work = stage.work(id);
    assert_eq!(
        (Some(&point.commit), point.at),
        (work.pushed.as_ref(), work.since)
    );
    assert_eq!(corrected(&stage, id), Corrected::Unknown);

    merge(&stage, id).await;

    assert_eq!(corrected(&stage, id), known(0, 0, true));
    // Its newest commit is still the clean one.
    assert_eq!(stage.world.truth().commit_looks, 0);
}

/// The engine doesn't have to run while it happens.
#[tokio::test(start_paused = true)]
async fn what_colleagues_did_before_the_merge_counts() {
    let (mut stage, id) = clean([]).await;
    stage.works.close().await;
    comment(&stage);
    let theirs = push_theirs(&stage);
    show_commits(&stage, Some(&theirs));
    stage.world.truth().prs[0].state = State::Merged(fixtures::at(1));
    stage.restart().await;
    stage.until_phase(id, Phase::Merged).await;

    assert_eq!(corrected(&stage, id), known(1, 1, true));
}

#[tokio::test(start_paused = true)]
async fn commits_that_github_does_not_show_leave_it_open() {
    let (stage, id) = clean([]).await;
    push_theirs(&stage);

    merge(&stage, id).await;

    assert_eq!(corrected(&stage, id), known(0, 0, false));
}

/// Without its steps, nobody can tell which commits are its own.
#[tokio::test(start_paused = true)]
async fn commits_that_could_be_its_own_leave_it_open() {
    let (mut stage, id) = clean([]).await;
    let theirs = push_theirs(&stage);
    show_commits(&stage, Some(&theirs));
    stage.works.close().await;
    stage.damage(
        "DROP TRIGGER work_steps_no_update;
         UPDATE work_steps SET json = 'x' WHERE seq = 1",
    );
    stage.world.truth().prs[0].state = State::Merged(fixtures::at(1));
    stage.restart().await;
    stage.until_phase(id, Phase::Merged).await;

    assert_eq!(corrected(&stage, id), known(0, 0, false));
}

#[tokio::test(start_paused = true)]
async fn what_the_agent_still_changes_is_no_correction() {
    let turns = [Turn::fixes("+visa"), finds_nothing()];
    let (stage, id) = clean(turns).await;
    let first = clean_point(&stage, id);
    stage.wish(id, Wish::SendBack("Also for Visa".into())).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;
    show_commits(&stage, None);
    // It counts from the first time on.
    assert_eq!(clean_point(&stage, id), first);
    assert_ne!(first.map(|point| point.commit), stage.work(id).pushed);

    merge(&stage, id).await;

    assert_eq!(corrected(&stage, id), known(0, 0, true));
    assert!(stage.world.truth().commit_looks > 0);
}

/// Although cruisectl has pushed them.
#[tokio::test(start_paused = true)]
async fn commits_of_the_user_are_corrections_too() {
    let (stage, id) = clean([finds_nothing()]).await;
    take_over(&stage, id).await;
    commit_by_hand(&stage, "+one");
    commit_by_hand(&stage, "+two");
    hand_back(&stage, id).await;
    stage.until_phase(id, Phase::Clean).await;
    show_commits(&stage, None);

    merge(&stage, id).await;

    assert_eq!(corrected(&stage, id), known(2, 0, true));
}

#[tokio::test(start_paused = true)]
async fn what_the_user_leaves_in_the_folder_is_a_correction_too() {
    for (change, count) in [("+mine", 1), ("", 0)] {
        let turns = [finds_nothing(), Turn::fixes("+visa"), finds_nothing()];
        let (stage, id) = clean(turns).await;
        take_over(&stage, id).await;
        let folder = |truth: &mut Truth| {
            let folder = truth.folders.get_mut(BRANCH).expect("a folder");
            folder.files.push_str(change);
        };
        folder(&mut stage.world.truth());
        hand_back(&stage, id).await;
        stage.until_phase(id, Phase::Clean).await;
        // The agent goes on with it, and that is its own again.
        if count > 0 {
            stage.wish(id, Wish::SendBack("Also for Visa".into())).await;
            stage.until_step(id, Step::Fix).await;
            stage.until_phase(id, Phase::Clean).await;
        }
        show_commits(&stage, None);

        merge(&stage, id).await;

        assert_eq!(corrected(&stage, id), known(count, 0, true), "{change}");
    }
}

/// Nobody looks at GitHub while the user has the work.
#[tokio::test(start_paused = true)]
async fn a_work_that_the_user_has_taken_over_can_have_more() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    let id = ids[0];
    stage.until_phase(id, Phase::Clean).await;
    stage.world.truth().plan.corrected = known(1, 0, true);
    sleep(Duration::from_secs(60 * 60)).await;

    take_over(&stage, id).await;
    assert_eq!(corrected(&stage, id), known(1, 0, false));

    hand_back(&stage, id).await;
    merge(&stage, id).await;
    assert_eq!(corrected(&stage, id), known(1, 0, true));
}

/// The version that notes it can be newer than the first time.
#[tokio::test(start_paused = true)]
async fn a_work_that_may_have_been_clean_before_stays_unknown() {
    let (mut stage, id) = office_in(plan(), [finds_nothing()]).await;
    stage.until_step(id, Step::Review).await;
    stage.works.close().await;
    stage.damage("DELETE FROM work_records");
    stage.restart().await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(clean_point(&stage, id), None);

    merge(&stage, id).await;

    assert_eq!(corrected(&stage, id), Corrected::Unknown);
}
