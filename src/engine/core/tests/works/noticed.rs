//! The list of what agents noticed outside of their stories.

use rusqlite::Connection;
use serde_json::json;

use super::super::hanging_disk::hang;
use super::*;
use crate::domain::noticed::{
    Claims, InCommit, Noticed, NoticedGap, NoticedPage, NoticedPutAway, Origin, StepNoticed,
};
use crate::domain::{Content, Subject};
use crate::store::saved_works;

const REFUND: &str = "The refund rounds to whole francs";
const EXPORT: &str = "The export has no test";

fn origin(step: u128) -> Origin {
    Origin {
        site: Some("example.atlassian.net".into()),
        repo: REPO.into(),
        story: key(STORY),
        step: Uuid::from_u128(step),
        at: Timestamp::from_second(i64::try_from(step).expect("small")).expect("a time"),
    }
}

fn of_step(step: u128, whats: &[&str]) -> StepNoticed {
    let list = whats.iter().map(|what| json!({ "what": what })).collect();
    StepNoticed {
        noticed: Claims::read(&list, str::to_owned).keep(&origin(step), |_| InCommit::No),
        gap: None,
    }
}

/// With a word about what isn't there. `None` if nobody knows how much.
fn incomplete(step: u128, whats: &[&str], left_out: Option<usize>) -> StepNoticed {
    let from = origin(step);
    StepNoticed {
        gap: Some(NoticedGap { from, left_out }),
        ..of_step(step, whats)
    }
}

/// An engine in whose database agents have noticed this.
async fn office(steps: Vec<StepNoticed>) -> Office {
    let office = Office::open(Plan::default()).await;
    let saved = saved_works().remove(0);
    let save = move |store: &mut crate::store::Store| {
        let save = |step| store.save_work_with(&saved, &[], &[], None, step);
        steps.iter().try_for_each(save)
    };
    office.t.engine.book().call(save).await.expect("save");
    office
}

impl Office {
    async fn noticed(&self) -> Result<NoticedPage, String> {
        match *self.t.engine.look_at(Subject::Noticed).await? {
            Content::Noticed(page) => Ok(*page),
            other => panic!("{other:?}"),
        }
    }

    fn database(&self) -> Connection {
        Connection::open(database(&self.t.dir)).expect("open")
    }
}

fn whats(page: &NoticedPage) -> Vec<Vec<&str>> {
    let groups = page.groups.iter();
    let whats = groups.map(|group| group.iter().map(|it| it.what.as_str()).collect());
    whats.collect()
}

#[tokio::test(start_paused = true)]
async fn what_agents_noticed_is_listed_with_what_is_missing() {
    let steps = vec![
        of_step(1, &[REFUND, EXPORT]),
        incomplete(2, &[REFUND], Some(2)),
    ];

    let page = office(steps).await.noticed().await.expect("a page");

    assert_eq!(whats(&page), [vec![REFUND, REFUND], vec![EXPORT]]);
    assert_eq!((page.gaps.len(), page.gaps[0].left_out), (1, 2));
    assert_eq!((page.older, page.problems), (0, Vec::new()));
}

#[tokio::test(start_paused = true)]
async fn what_the_user_puts_away_is_gone_and_the_others_stay() {
    let steps = vec![
        of_step(1, &[REFUND, EXPORT]),
        incomplete(2, &[REFUND], Some(2)),
        incomplete(3, &[], None),
    ];
    let office = office(steps).await;
    let page = office.noticed().await.expect("a page");
    let away = NoticedPutAway {
        noticed: page.groups[0].iter().map(Noticed::id).collect(),
        gaps: vec![Uuid::from_u128(2)],
    };

    let outcome = office.t.engine.work(WorkRequest::PutAway(away)).await;

    assert_eq!(outcome, done(""));
    let page = office.noticed().await.expect("a page");
    assert_eq!(whats(&page), [[EXPORT]]);
    let gap = &page.gaps[0];
    assert_eq!(
        (gap.steps.clone(), gap.may_be_more),
        (vec![Uuid::from_u128(3)], true)
    );
}

/// The user would wait for it without a word.
#[tokio::test(start_paused = true)]
async fn a_disk_that_hangs_is_told_after_a_while() {
    let office = office(vec![of_step(1, &[REFUND])]).await;
    let release = hang(&office.t).await;
    let engine = office.t.engine.clone();
    let asked = tokio::spawn(async move { engine.look_at(Subject::Noticed).await });

    // The clock does not go on by itself while something waits for the disk.
    for _ in 0..40 {
        tokio::time::advance(Duration::from_secs(1)).await;
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    assert!(asked.is_finished(), "the list still waits");
    drop(release);
    let why = "The disk of this computer didn't answer in time.";
    assert_eq!(asked.await.expect("an answer").err().as_deref(), Some(why));
}

/// Or the user would take what is left for all of it.
#[tokio::test(start_paused = true)]
async fn what_can_not_be_read_is_told() {
    let steps = vec![incomplete(1, &[REFUND, EXPORT], None)];
    let office = office(steps).await;
    let damage = "UPDATE noticed SET json = 'x' WHERE nth = 1; UPDATE noticed_gaps SET json = 'x'";
    office.database().execute_batch(damage).expect("damage");

    let page = office.noticed().await.expect("a page");

    assert_eq!(whats(&page), [[REFUND]]);
    let problems = [
        "Could not read 1 report about what an agent noticed, so it was skipped.",
        "Could not read 1 note about reports that are missing, so it was skipped.",
    ];
    assert_eq!(page.problems, problems);
}

/// An empty list would look as if no agent had noticed anything.
#[tokio::test(start_paused = true)]
async fn a_database_that_does_not_answer_is_no_empty_list() {
    let office = office(vec![of_step(1, &[REFUND])]).await;
    let away = NoticedPutAway {
        noticed: vec![office.noticed().await.expect("a page").groups[0][0].id()],
        gaps: Vec::new(),
    };
    let hide = "ALTER TABLE noticed RENAME TO hidden";
    office.database().execute_batch(hide).expect("rename");

    assert!(office.noticed().await.is_err());
    let outcome = office.t.engine.work(WorkRequest::PutAway(away)).await;
    assert!(matches!(outcome, ActionOutcome::Failed(_)), "{outcome:?}");
}
