//! The numbers about works, from what is saved of them.

use rusqlite::Connection;

use super::super::hanging_disk::hang;
use super::*;
use crate::domain::noticed::StepNoticed;
use crate::domain::numbers::{Filter, NumbersPage};
use crate::domain::{Content, Subject};
use crate::store::{Store, saved_works, work_records};

/// An engine in whose database are these records.
async fn office() -> Office {
    let office = Office::open(Plan::default()).await;
    let saved = saved_works().remove(0);
    let save = move |store: &mut Store| {
        let nothing = StepNoticed::default();
        let mut records = work_records().into_iter();
        records.try_for_each(|x| store.save_work_with(&saved, &[], &[], Some(&x), &nothing))
    };
    office.t.engine.book().call(save).await.expect("save");
    office
}

async fn numbers(office: &Office, filter: Filter) -> Result<NumbersPage, String> {
    match *office.t.engine.look_at(Subject::Numbers(filter)).await? {
        Content::Numbers(page) => Ok(*page),
        other => panic!("{other:?}"),
    }
}

fn change(office: &Office, sql: &str) {
    let database = Connection::open(database(&office.t.dir)).expect("open");
    database.execute_batch(sql).expect("change");
}

#[tokio::test(start_paused = true)]
async fn the_numbers_come_from_the_saved_records() {
    let office = office().await;
    let other = Filter {
        repo: Some("shop/other".into()),
        ..Filter::default()
    };

    let page = numbers(&office, Filter::default()).await.expect("numbers");

    let expected = NumbersPage::new(&work_records(), &Filter::default(), Vec::new());
    assert_eq!(page.numbers.all.finished, 1);
    assert_eq!(page, expected);
    let page = numbers(&office, other).await.expect("numbers");
    assert_eq!(page.numbers.all.finished, 0);
}

/// Or the user would take the rest for all of it.
#[tokio::test(start_paused = true)]
async fn a_record_that_can_not_be_read_is_told() {
    let office = office().await;
    change(
        &office,
        "UPDATE work_records SET json = 'x' WHERE rowid = 1",
    );

    let page = numbers(&office, Filter::default()).await.expect("numbers");

    assert_eq!(page.numbers.all.finished, 0);
    assert_eq!(page.numbers.all.dropped, 1);
    let problem = "Could not read 1 record of an agent's work, so it was skipped.";
    assert_eq!(page.problems, [problem]);
}

/// Zeros would look as if no agent had done anything.
#[tokio::test(start_paused = true)]
async fn a_database_that_does_not_answer_is_no_zero() {
    let office = office().await;
    change(&office, "ALTER TABLE work_records RENAME TO hidden");

    assert!(numbers(&office, Filter::default()).await.is_err());
}

/// The user would wait for it without a word.
#[tokio::test(start_paused = true)]
async fn numbers_from_a_disk_that_hangs_are_told_after_a_while() {
    let office = office().await;
    let release = hang(&office.t).await;
    let engine = office.t.engine.clone();
    let at = Subject::Numbers(Filter::default());
    let asked = tokio::spawn(async move { engine.look_at(at).await });

    // The clock does not go on by itself while something waits for the disk.
    for _ in 0..40 {
        tokio::time::advance(Duration::from_secs(1)).await;
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    assert!(asked.is_finished(), "the numbers still wait");
    drop(release);
    let why = "The disk of this computer didn't answer in time.";
    assert_eq!(asked.await.expect("an answer").err().as_deref(), Some(why));
}
