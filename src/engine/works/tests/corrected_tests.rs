//! What people still did to a pull request that was called clean.

use serde_json::json;

use super::fix_tests::{remark, remarked};
use super::hand_back_tests::{commit_by_hand, hand_back, take_over};
use super::review_tests::{finding, finds_nothing, leaves, office_in, plan, point, review, says};
use super::*;
use crate::domain::review::Decision;
use crate::domain::samples::{noted, picked};
use crate::domain::work::Picked;

const BRANCH: &str = "feat/pay-1";

fn known(commits: u32, conversations: u32, is_all: bool) -> Corrected {
    Corrected::Known {
        commits,
        conversations,
        sent_back: 0,
        is_all,
    }
}

/// The same after the user has sent it back so often.
fn with_sent_back(corrected: Corrected, count: u32) -> Corrected {
    (0..count).fold(corrected, |corrected, _| corrected.sent_back())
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
        is_empty: false,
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

/// Somebody merges it, two minutes from now.
fn merge_soon(stage: &Stage) {
    let at = stage.world.time() + SignedDuration::from_mins(2);
    stage.world.truth().prs[0].state = State::Merged(at);
}

async fn merge(stage: &Stage, id: WorkId) {
    merge_soon(stage);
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
    merge_soon(&stage);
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
    merge_soon(&stage);
    stage.restart().await;
    stage.until_phase(id, Phase::Merged).await;

    assert_eq!(corrected(&stage, id), known(0, 0, false));
}

/// The next look can come long after it.
#[tokio::test(start_paused = true)]
async fn what_colleagues_say_after_the_merge_does_not_count() {
    let (mut stage, id) = clean([]).await;
    stage.works.close().await;
    stage.world.truth().prs[0].state = State::Merged(stage.world.time());
    comment(&stage);
    stage.restart().await;
    stage.until_phase(id, Phase::Merged).await;

    assert_eq!(corrected(&stage, id), known(0, 0, true));
}

/// Nothing else of the work changes with such a look.
#[tokio::test(start_paused = true)]
async fn what_a_look_has_seen_outlives_the_engine() {
    let (mut stage, id) = clean([]).await;
    comment(&stage);
    sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(corrected(&stage, id), known(0, 1, true));
    let saved = stage.saved(id);
    stage.kill();
    stage.world.truth().plan.talk = None;
    merge_soon(&stage);
    stage.start().await;
    assert_eq!(stage.saved(id), saved);
    stage.until_phase(id, Phase::Merged).await;

    assert_eq!(corrected(&stage, id), known(0, 1, true));
}

/// The commits of the agent are none by themselves.
#[tokio::test(start_paused = true)]
async fn what_the_user_has_the_agent_change_is_a_correction() {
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

    let sent_back = with_sent_back(known(0, 0, true), 1);
    assert_eq!(corrected(&stage, id), sent_back);
    assert!(stage.world.truth().commit_looks > 0);
}

#[tokio::test(start_paused = true)]
async fn only_what_the_user_really_sends_back_after_it_was_clean_counts() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    let id = ids[0];
    // Before it is clean, that is part of building it.
    stage.until_step(id, Step::Build).await;
    stage.wish(id, Wish::Pause).await;
    stage.wish(id, Wish::SendBack("Also for Visa".into())).await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(corrected(&stage, id), Corrected::Unknown);
    stage.world.truth().plan.corrected = known(0, 0, true);
    // Nobody can do anything with that.
    let blank = stage.works.wish(id, Wish::SendBack(" ".into())).await;
    assert!(blank.is_err());
    // These change nothing of the pull request.
    stage.wish(id, Wish::Pause).await;
    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::Clean).await;

    merge(&stage, id).await;

    assert_eq!(corrected(&stage, id), known(0, 0, true));
}

#[tokio::test(start_paused = true)]
async fn a_note_of_the_user_on_a_line_is_a_correction_too() {
    let (stage, id) = clean([Turn::fixes("+visa"), finds_nothing()]).await;
    let notes = vec![noted()];
    let text = String::new();
    stage.wish(id, Wish::SendNotes { text, notes }).await;

    assert_eq!(corrected(&stage, id), with_sent_back(Corrected::Unknown, 1));
}

/// Whoever gives a comment to the agent says that it is no praise.
#[tokio::test(start_paused = true)]
async fn a_general_comment_that_the_user_gives_to_the_agent_is_a_correction() {
    let turns = [Turn::fixes("+visa"), finds_nothing()];
    let (stage, id) = clean(turns).await;
    let comment = Picked {
        place: None,
        ..picked()
    };
    assert_eq!(stage.works.pick(id, comment).await, Ok(()));
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;
    show_commits(&stage, None);

    merge(&stage, id).await;

    let sent_back = with_sent_back(known(0, 0, true), 1);
    assert_eq!(corrected(&stage, id), sent_back);
}

#[tokio::test(start_paused = true)]
async fn a_comment_that_the_agent_does_not_get_is_no_correction() {
    let (stage, id) = clean([Turn::fixes("+visa"), finds_nothing()]).await;
    let blank = Picked {
        text: " ".into(),
        ..picked()
    };
    // The second way is that of a window that doesn't know the newest state.
    assert!(stage.works.pick(id, blank.clone()).await.is_err());
    assert!(stage.works.wish(id, Wish::Pick(blank)).await.is_err());
    assert_eq!(corrected(&stage, id), Corrected::Unknown);

    assert_eq!(stage.works.pick(id, picked()).await, Ok(()));
    assert!(stage.works.pick(id, picked()).await.is_err());
    assert!(stage.works.wish(id, Wish::Pick(picked())).await.is_err());

    assert_eq!(corrected(&stage, id), with_sent_back(Corrected::Unknown, 1));
}

/// A work that is clean although its reviewer has found something small.
async fn clean_with_a_finding() -> (Stage, WorkId, Open) {
    let small = finding("An odd name", "low");
    let turns = [
        review("met", &json!([small]), &json!([])),
        Turn::fixes("+name"),
        says("gone"),
    ];
    let (stage, id) = office_in(plan(), turns).await;
    stage.until_phase(id, Phase::Clean).await;
    let point = point(&stage, id);
    (stage, id, point)
}

#[tokio::test(start_paused = true)]
async fn a_finding_that_the_user_wants_fixed_after_all_is_a_correction() {
    let (stage, id, point) = clean_with_a_finding().await;
    let decide = |decision| stage.works.decide(id, point.clone(), decision);
    // That changes nothing of the pull request.
    assert_eq!(decide(leaves("Not now")).await, Ok(()));
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(corrected(&stage, id), known(0, 0, true));

    assert_eq!(decide(Decision::Wants).await, Ok(()));
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;
    show_commits(&stage, None);
    merge(&stage, id).await;

    let sent_back = with_sent_back(known(0, 0, true), 1);
    assert_eq!(corrected(&stage, id), sent_back);
}

/// A window can still show it as open.
#[tokio::test(start_paused = true)]
async fn a_finding_can_not_be_wanted_any_more_after_the_merge() {
    let (stage, id, point) = clean_with_a_finding().await;
    merge(&stage, id).await;
    let is_wanted = true;

    let late = stage.works.wish(id, Wish::Decide { point, is_wanted });

    assert!(late.await.is_err());
    assert_eq!(corrected(&stage, id), known(0, 0, true));
}

/// The user has the folder before anybody could look what the agent had written.
#[tokio::test(start_paused = true)]
async fn what_an_agent_had_written_when_the_user_took_over_leaves_it_open() {
    // The first fix is cut short, and the order still stands after that.
    let turns = [finds_nothing(), Turn::fixes("+visa"), finds_nothing()];
    let (stage, id) = clean(turns).await;
    stage.wish(id, Wish::SendBack("Also for Visa".into())).await;
    stage.until_step(id, Step::Fix).await;
    let write = |truth: &mut Truth| {
        let folder = truth.folders.get_mut(BRANCH).expect("a folder");
        folder.files.push_str("+half");
    };
    write(&mut stage.world.truth());
    take_over(&stage, id).await;
    hand_back(&stage, id).await;
    stage.until_phase(id, Phase::Clean).await;
    show_commits(&stage, None);

    merge(&stage, id).await;

    let sent_back = with_sent_back(known(0, 0, false), 1);
    assert_eq!(corrected(&stage, id), sent_back);
}

/// The commit can be done, although nobody has heard of it.
#[tokio::test(start_paused = true)]
async fn a_commit_of_the_agent_during_a_takeover_is_none_of_the_user() {
    let turns = [Turn::fixes("+visa"), finds_nothing(), finds_nothing()];
    let (stage, id) = clean(turns).await;
    stage.wish(id, Wish::SendBack("Also for Visa".into())).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_step(id, Step::Commit).await;
    take_over(&stage, id).await;
    hand_back(&stage, id).await;
    stage.until_phase(id, Phase::Clean).await;
    show_commits(&stage, None);

    merge(&stage, id).await;

    let Corrected::Known { commits, .. } = corrected(&stage, id) else {
        panic!("it was read");
    };
    assert_eq!(commits, 0);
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

        let sent_back = with_sent_back(known(count, 0, true), count);
        assert_eq!(corrected(&stage, id), sent_back, "{change}");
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
    let turns = [finds_nothing(), Turn::fixes("+visa"), finds_nothing()];
    let (mut stage, id) = office_in(plan(), turns).await;
    stage.until_step(id, Step::Review).await;
    stage.works.close().await;
    stage.damage("DELETE FROM work_records");
    stage.restart().await;
    stage.until_phase(id, Phase::Clean).await;
    assert_eq!(clean_point(&stage, id), None);
    stage.wish(id, Wish::SendBack("Also for Visa".into())).await;
    stage.until_step(id, Step::Fix).await;
    stage.until_phase(id, Phase::Clean).await;

    merge(&stage, id).await;

    assert_eq!(corrected(&stage, id), Corrected::Unknown);
}
