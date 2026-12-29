//! The start of the engine, also with a damaged database.

use super::*;
use crate::domain::{OwnTaskKind, samples};

const LOADING: &str = "cruisectl is still loading. Try again in a moment.";

/// Else its key could get to Jira.
#[tokio::test(start_paused = true)]
async fn a_work_without_a_story_belongs_to_no_account_of_jira() {
    let stage = Stage::new(Plan::default(), settings());
    stage.start().await;
    for (story, has_account) in [
        (fixtures::key("PAY-1"), true),
        (OwnTaskKind::TidyUp.key(Uuid::nil()), false),
    ] {
        let mut new = new_work(1 + usize::from(has_account));
        new.story = story;
        new.beside.account = Some(samples::account());
        let id = stage.works.add(new).await.expect("add");
        assert_eq!(stage.saved(id).beside.account.is_some(), has_account);
    }
}

/// Or a work would be there twice.
#[tokio::test(start_paused = true)]
async fn nothing_can_be_added_before_all_is_loaded() {
    let stage = Stage::new(Plan::default(), settings());

    let early = stage.works.add(new_work(1)).await;
    assert_eq!(early, Err(LOADING.into()));
    let nobody = WorkId(Uuid::nil());
    assert_eq!(stage.works.move_to(nobody, 0).await, Err(LOADING.into()));
    let wish = stage.works.wish(nobody, Wish::Pause).await;
    assert_eq!(wish, Err(LOADING.into()));

    stage.book.is_slow.store(true, Ordering::Relaxed);
    let ((), added) = tokio::join!(stage.start(), stage.works.add(new_work(1)));
    let id = added.expect("it waits until all is loaded");

    assert_eq!(stage.works.states().len(), 1);
    stage.until_phase(id, Phase::Clean).await;
}

#[tokio::test(start_paused = true)]
async fn a_saved_work_keeps_its_branch_during_the_start() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_step(ids[0], Step::Plan).await;
    stage.kill();
    stage.book.is_slow.store(true, Ordering::Relaxed);

    let ((), added) = tokio::join!(stage.start(), stage.works.add(new_work(1)));

    let error = added.expect_err("the branch is taken");
    assert!(error.contains("PAY-1 already works on"), "{error}");
    assert_eq!(stage.works.states().len(), 1);
}

/// Nobody else may use its folder, even before anything has looked there.
#[tokio::test(start_paused = true)]
async fn a_work_with_an_open_step_is_busy_right_after_the_start() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_step(ids[0], Step::Build).await;

    stage.restart().await;

    assert!(stage.state(ids[0]).is_busy);
}

/// Works without a place come last, so none of them needs it.
#[tokio::test(start_paused = true)]
async fn a_damaged_queue_holds_up_no_work() {
    let damages = [
        (
            "INSERT INTO queue (work) VALUES (x'ff')",
            "Could not read 1 place in the queue, so it was skipped.",
        ),
        (
            "DROP TABLE queue",
            "Could not read in which order new works begin, so the oldest comes first. \
             Move them if you want another order.",
        ),
    ];
    for (sql, expected) in damages {
        let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
        stage.works.close().await;
        stage.damage(sql);
        stage.kill();

        let problems = stage.works.start().await.expect("start");

        assert_eq!(problems, [expected]);
        stage.until_phase(ids[0], Phase::Clean).await;
    }
}

/// Without its login a work can't do anything on GitHub.
#[tokio::test(start_paused = true)]
async fn a_damaged_note_beside_a_work_leaves_its_login() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_step(ids[0], Step::Plan).await;
    stage.works.close().await;
    stage.damage("UPDATE works SET beside = json_set(beside, '$.last_run', 7)");
    stage.kill();

    let problems = stage.works.start().await.expect("start");

    assert_eq!(problems.len(), 1, "{problems:?}");
    stage.until_phase(ids[0], Phase::Clean).await;
}

/// Nobody knows what is on its branch, or whether its agent has pushed something.
#[tokio::test(start_paused = true)]
async fn a_work_that_can_not_be_read_keeps_its_branch() {
    let (mut stage, ids) = Stage::with(Plan::default(), settings(), 1).await;
    stage.until_step(ids[0], Step::Plan).await;
    stage.works.close().await;
    stage.damage("UPDATE works SET id = 'x'");
    stage.kill();
    let problems = stage.works.start().await.expect("start");
    assert_eq!(problems, ["Could not read 1 work, so it was skipped."]);

    let mut again = new_work(1);
    again.repo = "Shop/Pay".into();
    let text = "An earlier work on the branch feat/pay-1 of Shop/Pay can't be read, so nobody \
        knows how far it came. Look at that branch. If you want to begin anew, put \
        something new before the key in \"branch\" for this repo in your settings.";
    assert_eq!(stage.works.add(again).await, Err(text.into()));

    stage.works.add(new_work(2)).await.expect("another branch");
}

/// The name of its branch depends on whether GitHub said that the repo is public.
#[tokio::test(start_paused = true)]
async fn a_work_that_can_not_be_read_keeps_its_story() {
    const USUAL: &str = "{type}/{key}-{title}";
    let cases = [
        ("PAY-1", USUAL, USUAL, true),
        // As the text says it.
        ("PAY-1", USUAL, "again/{key}-{title}", false),
        ("PAY-1", "{key}", "again/{key}", false),
        ("PAY-1", "{type}/{key}{title}", "{type}/{key}{title}", true),
        ("shop/pay#1", USUAL, USUAL, true),
        ("shop/pay#1", USUAL, "again/{key}-{title}", false),
        ("shop/pay#1", "v1/{key}", "v1/again-{key}", false),
        ("shop/pay#1", "1/{key}-{title}", "1/{key}-{title}", true),
        ("shop/pay#1", "1/{key}-{title}", "1/again-{key}", false),
        ("shop/pay#12", "2012/{key}", "2012/again/{key}", false),
        ("shop/Web--x#12", USUAL, USUAL, true),
        ("shop/a..b#12", USUAL, USUAL, true),
    ];
    let with = |story: &str, pattern: &str, title: &str| {
        let story = StoryKey(story.into());
        let of = |pattern| branch_name("shop/pay", pattern, &story, title, "Story");
        NewWork {
            branch: of(pattern).expect("a branch"),
            up_to_key: of(up_to_key(pattern)).expect("a start"),
            story: story.clone(),
            ..new_work(1)
        }
    };
    for (story, old, new, is_kept) in cases {
        for titles in [["2 cards", ""], ["", "2 cards"]] {
            let [first, second] = titles;
            let (first, second) = (with(story, old, first), with(story, new, second));
            let about = format!("{} and {}", first.branch, second.branch);
            let mut stage = Stage::new(Plan::default(), settings());
            stage.start().await;
            let text = format!("An earlier work on the branch {} of", first.branch);
            let id = stage.works.add(first).await.expect("add");
            stage.until_step(id, Step::Plan).await;
            stage.works.close().await;
            stage.damage("UPDATE works SET id = 'x'");
            stage.kill();
            stage.works.start().await.expect("start");

            let answer = stage.works.add(second).await;

            let refused = answer.is_err_and(|why| why.starts_with(&text));
            assert_eq!(refused, is_kept, "{about}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_work_that_can_not_be_read_keeps_only_its_story_and_its_branch() {
    let new = |number: usize, branch: &str| NewWork {
        story: StoryKey(format!("shop/pay#{number}")),
        branch: branch.into(),
        up_to_key: "feat/1".into(),
        ..new_work(1)
    };
    let mut stage = Stage::new(Plan::default(), settings());
    stage.start().await;
    let first = new(1, "feat/1-tax");
    let id = stage.works.add(first).await.expect("add");
    stage.until_step(id, Step::Plan).await;
    stage.works.close().await;
    stage.damage("UPDATE works SET id = 'x'");
    stage.kill();
    stage.works.start().await.expect("start");

    let answer = stage.works.add(new(12, "feat/1-tax")).await;
    assert!(answer.is_err_and(|why| why.starts_with("An earlier work on the branch")));
    let other = stage.works.add(new(12, "feat/12-tax")).await;
    other.expect("another story");
}
