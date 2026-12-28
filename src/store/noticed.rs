//! What agents noticed outside of their stories. It belongs to no work, since it has to outlive
//! the one in which an agent noticed it.

use rusqlite::Transaction;

use super::{Loaded, Store, StoreError};
use crate::domain::noticed::{Noticed, NoticedGap, NoticedId, NoticedPutAway, StepNoticed};

const NAMES: [&str; 2] = [
    "report about what an agent noticed",
    "reports about what agents noticed",
];
const GAPS: [&str; 2] = [
    "note about reports that are missing",
    "notes about reports that are missing",
];

/// The same step can be saved twice, if nobody knows whether the first time has worked.
pub(super) fn put(tx: &Transaction<'_>, of_step: &StepNoticed) -> Result<(), StoreError> {
    let mut one = tx.prepare(
        "INSERT INTO noticed (step, nth, json) VALUES (?1, ?2, ?3)
         ON CONFLICT (step, nth) DO UPDATE SET json = excluded.json",
    )?;
    for noticed in &of_step.noticed {
        let nth = i64::try_from(noticed.nth).unwrap_or(i64::MAX);
        let json = serde_json::to_string(noticed)?;
        one.execute((noticed.from.step.to_string(), nth, json))?;
    }
    if let Some(gap) = &of_step.gap {
        tx.execute(
            "INSERT INTO noticed_gaps (step, json) VALUES (?1, ?2)
             ON CONFLICT (step) DO UPDATE SET json = excluded.json",
            (gap.from.step.to_string(), serde_json::to_string(gap)?),
        )?;
    }
    Ok(())
}

impl Store {
    /// In the order in which they were saved. Whoever shows them has to show the problems too,
    /// and the [`noticed_gaps`](Self::noticed_gaps).
    pub fn noticed(&self) -> Result<Loaded<Noticed>, StoreError> {
        let mut query = self
            .conn
            .prepare("SELECT json FROM noticed ORDER BY rowid")?;
        Loaded::from_rows(query.query([])?, NAMES)
    }

    /// The steps that told more than what is in [`noticed`](Self::noticed).
    pub fn noticed_gaps(&self) -> Result<Loaded<NoticedGap>, StoreError> {
        let sql = "SELECT json FROM noticed_gaps ORDER BY rowid";
        let mut query = self.conn.prepare(sql)?;
        Loaded::from_rows(query.query([])?, GAPS)
    }

    /// Deletes them for good. Whatever isn't there any more is fine.
    pub fn put_noticed_away(&mut self, away: &NoticedPutAway) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        for NoticedId { step, nth } in &away.noticed {
            let nth = i64::try_from(*nth).unwrap_or(i64::MAX);
            let sql = "DELETE FROM noticed WHERE step = ?1 AND nth = ?2";
            tx.execute(sql, (step.to_string(), nth))?;
        }
        for step in &away.gaps {
            let sql = "DELETE FROM noticed_gaps WHERE step = ?1";
            tx.execute(sql, [step.to_string()])?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::*;
    use crate::domain::StoryKey;
    use crate::domain::noticed::{Claims, InCommit, Origin};
    use crate::domain::samples::at;
    use crate::store::tests::temp_store;
    use crate::store::works::tests::saved_works;

    fn origin(step: u128, site: Option<&str>) -> Origin {
        Origin {
            site: site.map(String::from),
            repo: "shop/pay".into(),
            story: StoryKey("PAY-1".into()),
            step: Uuid::from_u128(step),
            at: at(3),
        }
    }

    /// One of each form that is saved.
    pub fn noticed() -> Vec<Noticed> {
        let one = |file: Option<&str>, why: Option<&str>| json!({ "file": file, "line": 12, "what": "The refund rounds", "why": why });
        let why = Some("Customers get too little back.");
        let list = json!([
            one(Some("src/refund.rs"), why),
            one(Some("src/none.rs"), why),
            one(Some("src/unread.rs"), None),
            one(None, why),
        ]);
        let claims = Claims::read(&list, str::to_owned);
        claims.keep(
            &origin(1, Some("example.atlassian.net")),
            |path| match path {
                "src/refund.rs" => InCommit::Yes { lines: None },
                "src/none.rs" => InCommit::No,
                _ => InCommit::Unknown,
            },
        )
    }

    pub fn noticed_gaps() -> [NoticedGap; 2] {
        [(1, Some(2)), (2, None)].map(|(step, left_out)| NoticedGap {
            from: origin(step, None),
            left_out,
        })
    }

    pub fn of_step() -> StepNoticed {
        StepNoticed {
            noticed: noticed(),
            gap: Some(noticed_gaps()[0].clone()),
        }
    }

    /// Or a kill between the two would lose them, since nobody reads an answer twice.
    #[test]
    fn a_step_is_not_saved_without_what_its_agent_noticed() {
        for table in ["noticed", "noticed_gaps"] {
            let (_dir, mut store) = temp_store();
            let saved = saved_works().remove(0);
            let refuse = format!(
                "CREATE TRIGGER refuse BEFORE INSERT ON {table}
                BEGIN SELECT RAISE(ABORT, 'refused'); END"
            );
            store.conn.execute_batch(&refuse).expect("a trigger");

            let result = store.save_work_with(&saved, &[], &[], None, &of_step());

            assert!(result.is_err(), "{table}");
            assert_eq!(store.works().expect("load").items, []);
            assert_eq!(store.noticed().expect("load").items, []);
        }
    }

    #[test]
    fn what_agents_noticed_stays_when_the_work_is_forgotten() {
        let (_dir, mut store) = temp_store();
        let saved = saved_works().remove(0);
        store
            .save_work_with(&saved, &[], &[], None, &of_step())
            .expect("save");

        store.forget_work(saved.work.id, &[]).expect("forget");

        assert_eq!(store.noticed().expect("load").items, noticed());
        let gaps = store.noticed_gaps().expect("load").items;
        assert_eq!(gaps, noticed_gaps()[..1]);
    }

    /// The same step can be saved twice, and says the same then.
    #[test]
    fn the_same_report_is_kept_once() {
        let (_dir, mut store) = temp_store();
        let saved = saved_works().remove(0);
        for _ in 0..2 {
            store
                .save_work_with(&saved, &[], &[], None, &of_step())
                .expect("save");
        }

        assert_eq!(store.noticed().expect("load").items, noticed());
        assert_eq!(store.noticed_gaps().expect("load").items.len(), 1);
    }

    #[test]
    fn a_report_that_can_not_be_read_is_a_problem() {
        let (_dir, mut store) = temp_store();
        let saved = saved_works().remove(0);
        store
            .save_work_with(&saved, &[], &[], None, &of_step())
            .expect("save");
        let damage =
            "UPDATE noticed SET json = 'x' WHERE nth = 1; UPDATE noticed_gaps SET json = 'x'";
        store.conn.execute_batch(damage).expect("damage");

        let (loaded, gaps) = (store.noticed(), store.noticed_gaps());

        let loaded = loaded.expect("load");
        assert_eq!(loaded.items.len(), noticed().len() - 1);
        let problem = "Could not read 1 report about what an agent noticed, so it was skipped.";
        assert_eq!(loaded.problems, [problem]);
        let problem = "Could not read 1 note about reports that are missing, so it was skipped.";
        assert_eq!(gaps.expect("load").problems, [problem]);
    }

    #[test]
    fn only_what_the_user_puts_away_goes() {
        let (_dir, mut store) = temp_store();
        let mut saved = saved_works().into_iter();
        let second = StepNoticed {
            noticed: Vec::new(),
            gap: Some(noticed_gaps()[1].clone()),
        };
        for of_step in [of_step(), second] {
            let saved = saved.next().expect("two works");
            let result = store.save_work_with(&saved, &[], &[], None, &of_step);
            result.expect("save");
        }
        let all = noticed();
        let away = |noticed: &[&Noticed], gaps: &[NoticedGap]| NoticedPutAway {
            noticed: noticed.iter().map(|it| it.id()).collect(),
            gaps: gaps.iter().map(|gap| gap.from.step).collect(),
        };

        // Another window can have done it already.
        for _ in 0..2 {
            let two = away(&[&all[0], &all[2]], &[]);
            store.put_noticed_away(&two).expect("put away");
        }

        let left = [all[1].clone(), all[3].clone()];
        assert_eq!(store.noticed().expect("load").items, left);
        assert_eq!(store.noticed_gaps().expect("load").items, noticed_gaps());

        let gap = away(&[], &noticed_gaps()[..1]);
        store.put_noticed_away(&gap).expect("put away");

        assert_eq!(store.noticed().expect("load").items, left);
        assert_eq!(
            store.noticed_gaps().expect("load").items,
            noticed_gaps()[1..]
        );
    }

    /// Or the user would see some of them again, and take them for new ones.
    #[test]
    fn either_all_of_them_go_or_none() {
        let (_dir, mut store) = temp_store();
        let saved = saved_works().remove(0);
        store
            .save_work_with(&saved, &[], &[], None, &of_step())
            .expect("save");
        let refuse = "CREATE TRIGGER refuse BEFORE DELETE ON noticed_gaps
            BEGIN SELECT RAISE(ABORT, 'refused'); END";
        store.conn.execute_batch(refuse).expect("a trigger");

        let all = NoticedPutAway {
            noticed: noticed().iter().map(Noticed::id).collect(),
            gaps: vec![noticed_gaps()[0].from.step],
        };
        let result = store.put_noticed_away(&all);

        assert!(result.is_err());
        assert_eq!(store.noticed().expect("load").items, noticed());
    }
}
