//! What the user can have done with Git and on GitHub before they give a work back.

use super::*;
use crate::engine::hosting::seen;

const BRANCH: &str = "feat/pay-1";

fn folder(truth: &mut Truth) -> &mut world::Folder {
    truth.folders.get_mut(BRANCH).expect("a folder")
}

fn newest(truth: &mut Truth) -> Commit {
    folder(truth).commits.last().expect("a commit").clone()
}

/// The user commits something in the folder.
pub fn commit_by_hand(stage: &Stage, more: &str) -> Commit {
    let mut truth = stage.world.truth();
    let parents = vec![newest(&mut truth).sha];
    let folder = folder(&mut truth);
    folder.files.push_str(more);
    let commit = Commit {
        sha: Sha(format!("by hand {}", folder.files)),
        parents,
        files: folder.files.clone(),
    };
    folder.commits.push(commit.clone());
    commit
}

pub async fn take_over(stage: &Stage, id: WorkId) {
    stage.wish(id, Wish::TakeOver).await;
    stage.until(id, "quiet", |state| !state.is_busy).await;
}

pub async fn hand_back(stage: &Stage, id: WorkId) {
    assert_eq!(stage.works.hand_back(id).await, Ok(()));
}

fn on_github(stage: &Stage) -> String {
    stage.world.truth().remote[BRANCH].files.clone()
}

/// A work whose pull request is there, and that the user has taken over.
async fn taken(plan: Plan) -> (Stage, WorkId) {
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    stage.until_phase(ids[0], Phase::Clean).await;
    take_over(&stage, ids[0]).await;
    (stage, ids[0])
}

/// The question about it says to do exactly this.
#[tokio::test(start_paused = true)]
async fn a_foreign_commit_that_the_user_has_merged_is_not_foreign_any_more() {
    let (stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    let id = ids[0];
    stage.until_phase(id, Phase::Clean).await;
    let theirs = {
        let mut truth = stage.world.truth();
        let base = truth.remote[BRANCH].clone();
        let theirs = Commit {
            sha: Sha("theirs".into()),
            parents: vec![base.sha],
            files: format!("{}+theirs", base.files),
        };
        truth.remote.insert(BRANCH.into(), theirs.clone());
        theirs
    };
    stage.wish(id, Wish::SendBack("Also for Visa".into())).await;
    let hold = stage.until_held(id).await;
    assert_eq!(hold, Hold::Needs(Need::ForeignCommit));

    take_over(&stage, id).await;
    {
        let mut truth = stage.world.truth();
        let ours = newest(&mut truth).sha;
        let folder = folder(&mut truth);
        folder.files.push_str("+theirs");
        let files = folder.files.clone();
        let parents = vec![ours, theirs.sha.clone()];
        let sha = Sha("the merge".into());
        folder.commits.push(theirs);
        folder.commits.push(Commit {
            sha,
            parents,
            files,
        });
    }
    hand_back(&stage, id).await;
    stage.until_phase(id, Phase::Clean).await;

    assert!(on_github(&stage).ends_with("+fix+theirs"));
}

#[tokio::test(start_paused = true)]
async fn what_the_user_has_pushed_by_hand_is_no_foreign_commit() {
    let (stage, id) = taken(Plan::default()).await;
    let first = commit_by_hand(&stage, "+one");
    stage.world.truth().remote.insert(BRANCH.into(), first);
    commit_by_hand(&stage, "+two");

    hand_back(&stage, id).await;
    stage.until_phase(id, Phase::Clean).await;

    assert!(on_github(&stage).ends_with("+one+two"));
}

/// Nobody looks at GitHub while the user has the work.
#[tokio::test(start_paused = true)]
async fn if_people_read_it_by_now_nothing_is_pushed_without_a_question() {
    let (stage, id) = taken(Plan::default()).await;
    let before = on_github(&stage);
    stage.world.truth().plan.is_sent = true;
    commit_by_hand(&stage, "+mine");

    hand_back(&stage, id).await;
    let hold = stage.until_held(id).await;

    let is_asked = matches!(hold, Hold::Needs(Need::NotFinished { .. }));
    assert!(is_asked, "{hold:?}");
    assert_eq!(on_github(&stage), before);
    // With a yes, it is pushed all the same.
    stage.wish(id, Wish::Go).await;
    stage.until_phase(id, Phase::WithTeam).await;
    assert!(on_github(&stage).ends_with("+mine"));
}

#[tokio::test(start_paused = true)]
async fn nothing_is_pushed_to_a_pull_request_that_was_merged_meanwhile() {
    let (stage, id) = taken(Plan::default()).await;
    let before = on_github(&stage);
    let merged = "2026-12-27T12:00:00Z".parse().expect("a time");
    stage.world.truth().prs[0].state = State::Merged(merged);
    commit_by_hand(&stage, "+mine");

    hand_back(&stage, id).await;
    let hold = stage.until_held(id).await;

    assert!(matches!(hold, Hold::Needs(Need::PrClosed(_))), "{hold:?}");
    assert_eq!(on_github(&stage), before);
}

/// Git can work while GitHub doesn't say anything about a pull request.
#[tokio::test(start_paused = true)]
async fn nothing_is_pushed_while_nobody_knows_who_reads_it() {
    let (stage, id) = taken(Plan::default()).await;
    let before = on_github(&stage);
    stage.world.truth().plan.hides_prs = true;
    commit_by_hand(&stage, "+mine");

    hand_back(&stage, id).await;
    let is_waiting = |state: &WorkState| state.saved.work.wait.is_some() && !state.is_busy;
    stage.until(id, "waiting", is_waiting).await;
    sleep(Duration::from_secs(5 * 60)).await;
    assert_eq!(on_github(&stage), before);

    stage.world.truth().plan.hides_prs = false;
    stage.until_phase(id, Phase::Clean).await;
    assert!(on_github(&stage).ends_with("+mine"));
}

/// All of it is tested and committed anew, so nothing depends on how the step ended.
#[tokio::test(start_paused = true)]
async fn a_commit_by_hand_after_one_that_was_cut_short_goes_on() {
    let plan = Plan {
        has_slow_messages: true,
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];
    stage.until_step(id, Step::Commit).await;
    take_over(&stage, id).await;
    let open = stage.work(id).step.map(|record| record.step);
    assert_eq!(open, Some(Step::Commit));
    commit_by_hand(&stage, "+mine");

    hand_back(&stage, id).await;
    stage.until_phase(id, Phase::Clean).await;

    assert!(on_github(&stage).ends_with("+mine"));
}

/// The same for a merge of the main branch that the last engine has left half done.
#[tokio::test(start_paused = true)]
async fn a_merge_that_the_user_has_solved_goes_on_after_the_hand_back() {
    let plan = Plan {
        has_moved_main: true,
        ..Plan::default()
    };
    let (mut stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];
    stage.until_step(id, Step::MergeMain).await;
    stage.kill();
    {
        let mut truth = stage.world.truth();
        let parents = vec![newest(&mut truth).sha, Sha("main".into())];
        let folder = folder(&mut truth);
        folder.half_merge = Some(folder.files.clone());
        folder.files = "solved by the user".into();
        folder.commits.push(Commit {
            sha: Sha("theirs".into()),
            parents,
            files: folder.files.clone(),
        });
    }
    stage.start().await;
    stage.until_held(id).await;

    take_over(&stage, id).await;
    assert_eq!(stage.work(id).step, None);
    stage.world.truth().plan.has_moved_main = false;
    hand_back(&stage, id).await;
    stage.until_phase(id, Phase::Clean).await;

    assert_eq!(on_github(&stage), "solved by the user");
}

#[tokio::test(start_paused = true)]
async fn a_folder_that_the_user_still_works_in_is_not_taken_back() {
    let (stage, id) = taken(Plan::default()).await;
    stage.world.truth().has_visitor = true;

    let refused = stage.works.hand_back(id).await;

    let text = "A terminal is still open there. You still have the work. Put that right, then \
                hand it back again.";
    assert_eq!(refused, Err(text.into()));
    assert_eq!(stage.work(id).hold, Some(Hold::TakenOver));
}

/// Before the tests, which can take long. The user still has their terminal then.
#[tokio::test(start_paused = true)]
async fn a_branch_that_lacks_the_newest_known_commit_is_not_taken_back() {
    let (stage, id) = taken(Plan::default()).await;
    let last = {
        let mut truth = stage.world.truth();
        folder(&mut truth).commits.pop().expect("a commit")
    };

    let refused = stage.works.hand_back(id).await.expect_err("no");

    assert!(
        refused.starts_with("The branch was rewritten."),
        "{refused}"
    );
    folder(&mut stage.world.truth()).commits.push(last);
    hand_back(&stage, id).await;
}

/// Also after another start of the engine, since the program can be one of an engine that
/// is long gone.
#[tokio::test(start_paused = true)]
async fn as_long_as_a_program_may_be_in_the_folder_the_user_can_see_that() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    let id = ids[0];
    stage.until_step(id, Step::Build).await;
    stage.world.truth().plan.is_loud = true;
    stage.restart().await;
    let is_waiting = |state: &WorkState| state.saved.work.wait.is_some() && !state.is_busy;
    stage.until(id, "waiting", is_waiting).await;
    take_over(&stage, id).await;
    let shown = |stage: &Stage| seen(stage.state(id), &[], false).step;

    for _ in 0..2 {
        for _ in 0..10 {
            sleep(Duration::from_secs(60)).await;
            assert_eq!(shown(&stage), Some(Step::Build));
        }
        stage.restart().await;
    }

    stage.world.truth().plan.is_loud = false;
    stage
        .until(id, "free", |state| state.saved.work.step.is_none())
        .await;
    assert_eq!(shown(&stage), None);
    assert_eq!(stage.work(id).hold, Some(Hold::TakenOver));
}

/// Only the user who has the folder can solve them there.
#[tokio::test(start_paused = true)]
async fn the_marks_of_our_merge_are_shown_to_the_user_who_has_the_folder() {
    let (stage, id) = taken(Plan::default()).await;
    let mut state = stage.state(id);
    let files = vec!["src/pay.rs".to_owned()];
    state.saved.work.open = vec![Open::Conflict(files.clone())];
    assert_eq!(seen(state.clone(), &[], false).conflict, files);
    state.saved.work.hold = Some(Hold::Paused);
    assert_eq!(seen(state, &[], false).conflict, Vec::<String>::new());
}

/// After a pause nothing is tested anew, so a commit of somebody else would be taken for ours.
#[tokio::test(start_paused = true)]
async fn a_strange_commit_during_a_pause_is_still_unclear() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    let id = ids[0];
    stage.until_step(id, Step::Commit).await;
    stage.wish(id, Wish::Pause).await;
    stage.kill();
    commit_by_hand(&stage, "+strange");
    stage.start().await;
    stage.wish(id, Wish::Go).await;
    sleep(Duration::from_secs(120)).await;
    let work = stage.work(id);
    assert_eq!(work.phase, Phase::Doing(Step::Commit));
    assert_eq!(work.wait.map(|wait| wait.why), Some(Why::StepUnclear));
}

/// Nobody looks at the folder again after that, so this is the last chance to tell the user.
#[tokio::test(start_paused = true)]
async fn a_strange_commit_in_a_dropped_work_is_still_unclear() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    let id = ids[0];
    stage.until_step(id, Step::Commit).await;
    stage.wish(id, Wish::Pause).await;
    stage.kill();
    commit_by_hand(&stage, "+strange");
    stage.start().await;
    stage.wish(id, Wish::Drop).await;
    sleep(Duration::from_secs(120)).await;
    let work = stage.work(id);
    assert_eq!(work.phase, Phase::Dropped);
    assert_eq!(work.step.map(|record| record.step), Some(Step::Commit));
}

#[tokio::test(start_paused = true)]
async fn a_merge_that_ends_while_the_user_only_looks_is_no_question() {
    let plan = Plan {
        has_moved_main: true,
        merges_cleanly: true,
        ..Plan::default()
    };
    let (stage, ids) = Stage::with(plan, settings(), 1).await;
    let id = ids[0];
    stage.until_step(id, Step::MergeMain).await;
    take_over(&stage, id).await;
    hand_back(&stage, id).await;
    stage.until_phase(id, Phase::Clean).await;
}

#[tokio::test(start_paused = true)]
async fn a_commit_of_the_user_is_remembered_beside_what_they_changed_after_it() {
    let (stage, id) = taken(Plan::default()).await;
    let mine = commit_by_hand(&stage, "+mine");
    folder(&mut stage.world.truth()).files.push_str("+more");
    hand_back(&stage, id).await;
    stage.wish(id, Wish::Pause).await;
    stage.until(id, "quiet", |state| !state.is_busy).await;

    let trees = stage.work(id).files.trees;
    let commit = trees.iter().position(|tree| tree.0 == mine.files);
    let files = trees.iter().position(|tree| tree.0.ends_with("+mine+more"));
    assert!(commit.is_some() && commit < files, "{trees:?}");
}
