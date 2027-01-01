//! Up to which commit the user has seen each pull request.

use super::{Loaded, Store, StoreError};
use crate::domain::{LastLook, PrId};

impl Store {
    pub fn save_last_look(&mut self, look: &LastLook) -> Result<(), StoreError> {
        let json = serde_json::to_string(look)?;
        let sql = "INSERT INTO last_looks (repo, number, json) VALUES (?1, ?2, ?3)
            ON CONFLICT (repo, number) DO UPDATE SET json = ?3";
        let PrId { repo, number } = &look.pr;
        self.conn.execute(sql, (repo, number, json))?;
        Ok(())
    }

    pub fn forget_last_look(&mut self, pr: &PrId) -> Result<(), StoreError> {
        let sql = "DELETE FROM last_looks WHERE repo = ?1 AND number = ?2";
        self.conn.execute(sql, (&pr.repo, pr.number))?;
        Ok(())
    }

    pub fn last_looks(&self) -> Result<Loaded<LastLook>, StoreError> {
        let sql = "SELECT json FROM last_looks ORDER BY repo, number";
        let mut query = self.conn.prepare(sql)?;
        let names = ["last look at a pull request", "last looks at pull requests"];
        Loaded::from_rows(query.query([])?, names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::samples::{last_look, pr_id};
    use crate::store::tests::temp_store;

    #[test]
    fn the_last_look_at_each_pull_request_is_kept() {
        let (_dir, mut store) = temp_store();
        let other = LastLook {
            pr: PrId {
                number: 99,
                ..pr_id()
            },
            ..last_look()
        };
        let newer = LastLook {
            before: None,
            ..last_look()
        };
        for look in [&last_look(), &other, &newer] {
            store.save_last_look(look).expect("save");
        }
        assert_eq!(
            store.last_looks().expect("load").items,
            [newer, other.clone()]
        );

        store.forget_last_look(&pr_id()).expect("forget");
        assert_eq!(store.last_looks().expect("load").items, [other]);
    }
}
