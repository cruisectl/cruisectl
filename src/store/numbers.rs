//! What stays of a work for the figures about the loop, also once it is forgotten.

use rusqlite::Transaction;

use super::{Loaded, Store, StoreError};
use crate::domain::numbers::{Corrected, WorkRecord};
use crate::domain::work::WorkId;

const NAMES: [&str; 2] = ["record of an agent's work", "records of agents' work"];

pub(super) fn put(tx: &Transaction<'_>, record: &WorkRecord) -> Result<(), StoreError> {
    let sql = "INSERT INTO work_records (work, json) VALUES (?1, ?2)
        ON CONFLICT (work) DO UPDATE SET json = ?2";
    let json = serde_json::to_string(record)?;
    tx.execute(sql, (record.work.0.to_string(), json))?;
    Ok(())
}

impl Store {
    /// Changes only what people have corrected. A record that isn't there or can't be read
    /// stays as it is.
    pub fn save_corrected(&mut self, work: WorkId, corrected: Corrected) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        let known: Loaded<WorkRecord> = {
            let mut query = tx.prepare("SELECT json FROM work_records WHERE work = ?1")?;
            Loaded::from_rows(query.query([work.0.to_string()])?, NAMES)?
        };
        for record in known.items {
            put(
                &tx,
                &WorkRecord {
                    corrected,
                    ..record
                },
            )?;
        }
        Ok(tx.commit()?)
    }

    /// In the order in which the works began. Whoever shows figures has to show the problems
    /// too, since a record that can't be read is missing in them.
    pub fn work_records(&self) -> Result<Loaded<WorkRecord>, StoreError> {
        let sql = "SELECT json FROM work_records ORDER BY rowid";
        let mut query = self.conn.prepare(sql)?;
        Loaded::from_rows(query.query([])?, NAMES)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::domain::StoryKey;
    use crate::domain::noticed::StepNoticed;
    use crate::domain::numbers::{End, Ending, Model, Ran, Stop, StopKind};
    use crate::domain::samples::at;
    use crate::domain::work::Spent;
    use crate::store::tests::temp_store;
    use crate::store::works::tests::{saved_works, work_id};

    /// One of each form that is saved.
    pub fn work_records() -> Vec<WorkRecord> {
        let full = WorkRecord {
            work: work_id(1),
            site: Some("example.atlassian.net".into()),
            story: StoryKey("PAY-1".into()),
            repo: "shop/pay".into(),
            ran: Ran {
                agent: Some("claude".into()),
                model: Model::Named("opus".into()),
            },
            began: Some(at(1)),
            end: Some(End {
                how: Ending::Merged,
                at: Some(at(9)),
            }),
            stops: [StopKind::Paused, StopKind::TestsRed]
                .map(|kind| Stop { kind, at: at(3) })
                .into(),
            has_all_stops: true,
            rounds: Some(2),
            spent: Some(Spent {
                seconds: 60,
                turns: Some(3),
                tokens: Some(4),
                cached: None,
                micro_dollars: Some(5),
                is_price_complete: false,
                unpriced: None,
            }),
            corrected: Corrected::Known {
                commits: 1,
                conversations: 2,
                sent_back: 0,
                is_all: true,
            },
        };
        let end = |how| Some(End { how, at: None });
        let model = |model| Ran {
            agent: Some("opencode".into()),
            model,
        };
        let others = [
            (
                end(Ending::Dropped),
                model(Model::ByProgram),
                Corrected::NeverClean,
            ),
            (
                end(Ending::ClosedWithTeam),
                model(Model::Several),
                Corrected::Unknown,
            ),
            (None, Ran::default(), Corrected::Unknown),
        ];
        let others = others.into_iter().zip(2..).map(|(other, number)| {
            let (end, ran, corrected) = other;
            WorkRecord {
                work: work_id(number),
                site: None,
                ran,
                began: None,
                end,
                stops: Vec::new(),
                has_all_stops: false,
                rounds: None,
                spent: None,
                corrected,
                ..full.clone()
            }
        });
        std::iter::once(full.clone()).chain(others).collect()
    }

    #[test]
    fn a_record_stays_when_its_work_is_forgotten() {
        let (_dir, mut store) = temp_store();
        let saved = saved_works().remove(0);
        let [first, second] = [0, 1].map(|nth| WorkRecord {
            work: saved.work.id,
            ..work_records().remove(nth)
        });
        for record in [Some(&first), Some(&second), None] {
            store
                .save_work_with(&saved, &[], &[], record, &StepNoticed::default())
                .expect("save");
        }

        store.forget_work(saved.work.id, &[]).expect("forget");

        assert_eq!(store.work_records().expect("load").items, [second]);
    }

    #[test]
    fn what_people_have_corrected_is_saved_alone() {
        let (_dir, mut store) = temp_store();
        let record = work_records().remove(0);
        let saved = saved_works().remove(0);
        assert_eq!(saved.work.id, record.work);
        let corrected = Corrected::Known {
            commits: 3,
            conversations: 4,
            sent_back: 5,
            is_all: false,
        };
        // Nobody has begun a record of it.
        store.save_corrected(record.work, corrected).expect("save");
        assert_eq!(store.work_records().expect("load").items, []);
        store
            .save_work_with(&saved, &[], &[], Some(&record), &StepNoticed::default())
            .expect("save");

        store.save_corrected(record.work, corrected).expect("save");

        let id = record.work;
        let changed = WorkRecord {
            corrected,
            ..record
        };
        assert_eq!(store.work_records().expect("load").items, [changed]);
        let json = "SELECT json FROM work_records";
        let read = |store: &Store| -> String {
            (store.conn.query_row(json, [], |row| row.get(0))).expect("a row")
        };
        let damage = "UPDATE work_records SET json = 'x'";
        store.conn.execute_batch(damage).expect("damage");
        store.save_corrected(id, corrected).expect("save");
        assert_eq!(read(&store), "x");
    }

    /// Or a kill between the two would leave a work whose record is wrong for good.
    #[test]
    fn a_work_is_not_saved_without_its_record() {
        let (_dir, mut store) = temp_store();
        let saved = saved_works().remove(0);
        let record = work_records().remove(0);
        store
            .save_work_with(&saved, &[], &[], Some(&record), &StepNoticed::default())
            .expect("save");
        let refuse = "CREATE TRIGGER refuse BEFORE INSERT ON work_records
            BEGIN SELECT RAISE(ABORT, 'refused'); END";
        store.conn.execute_batch(refuse).expect("a trigger");
        let mut later = saved.clone();
        later.work.round += 1;

        let result = store.save_work_with(&later, &[], &[], Some(&record), &StepNoticed::default());

        assert!(result.is_err());
        let works = store.works().expect("load").items;
        assert_eq!(works, [saved]);
    }

    /// Whoever shows the figures has to say that some are missing.
    #[test]
    fn a_record_that_can_not_be_read_is_a_problem() {
        let (_dir, mut store) = temp_store();
        let saved = saved_works().remove(0);
        for record in &work_records() {
            store
                .save_work_with(&saved, &[], &[], Some(record), &StepNoticed::default())
                .expect("save");
        }
        let damage = "UPDATE work_records SET json = 'x' WHERE rowid = 2";
        store.conn.execute_batch(damage).expect("damage");

        let loaded = store.work_records().expect("load");

        assert_eq!(loaded.items.len(), work_records().len() - 1);
        assert_eq!(
            loaded.problems,
            ["Could not read 1 record of an agent's work, so it was skipped."]
        );
    }
}
