//! Fixes for comments of colleagues. Like the works they are the user's own: nobody else has
//! them, so nothing empties the table, not even a logout.

use rusqlite::Row;
use uuid::Uuid;

use super::{Loaded, Store, StoreError};
use crate::domain::fixes::KeptFix;
use crate::domain::work::WorkId;

impl Store {
    /// It takes the place of the one with the same ID.
    pub fn save_fix(&mut self, fix: &KeptFix) -> Result<(), StoreError> {
        let json = serde_json::to_string(fix)?;
        let sql = "INSERT INTO fixes (id, json) VALUES (?1, ?2)
            ON CONFLICT (id) DO UPDATE SET json = ?2";
        self.conn.execute(sql, (fix.id.0.to_string(), json))?;
        Ok(())
    }

    pub fn forget_fix(&mut self, id: &WorkId) -> Result<(), StoreError> {
        let sql = "DELETE FROM fixes WHERE id = ?1";
        self.conn.execute(sql, [id.0.to_string()])?;
        Ok(())
    }

    pub fn fixes(&self) -> Result<Loaded<KeptFix>, StoreError> {
        let mut query = self.conn.prepare("SELECT json FROM fixes ORDER BY id")?;
        let names = ["fix for a comment", "fixes for comments"];
        Loaded::from_rows(query.query([])?, names)
    }

    /// Those that nobody can read too, since their folders may still hold a fix.
    pub fn ids_of_fixes(&self) -> Result<Vec<WorkId>, StoreError> {
        let mut query = self.conn.prepare("SELECT id FROM fixes ORDER BY id")?;
        let ids = query.query_map([], |row: &Row<'_>| row.get::<_, String>(0))?;
        let ids: Vec<String> = ids.collect::<Result<_, _>>()?;
        let ids = ids.iter().filter_map(|id| Uuid::parse_str(id).ok());
        Ok(ids.map(WorkId).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixes::FixState;
    use crate::domain::samples::{kept_fixes, made_fix};
    use crate::store::Copies;
    use crate::store::tests::temp_store;

    #[test]
    fn a_fix_is_kept_in_every_state_until_it_is_forgotten() {
        let (_dir, mut store) = temp_store();
        let all = kept_fixes();
        for fix in &all {
            store.save_fix(fix).expect("save");
        }
        assert_eq!(store.fixes().expect("load").items, all);

        store.forget_fix(&all[1].id).expect("forget");
        let left = store.fixes().expect("load").items;
        assert_eq!(left.len(), all.len() - 1);
        assert!(!left.contains(&all[1]));
    }

    #[test]
    fn a_fix_with_the_same_id_takes_the_place_of_the_old_one() {
        let (_dir, mut store) = temp_store();
        let making = KeptFix {
            state: FixState::Making,
            ..made_fix()
        };
        store.save_fix(&making).expect("save");
        store.save_fix(&made_fix()).expect("save");
        assert_eq!(store.fixes().expect("load").items, [made_fix()]);
    }

    #[test]
    fn a_fix_that_nobody_can_read_still_keeps_its_folder() {
        let (_dir, mut store) = temp_store();
        store.save_fix(&made_fix()).expect("save");
        let sql = "UPDATE fixes SET json = '{}'";
        store.conn.execute(sql, []).expect("damage");
        let loaded = store.fixes().expect("load");
        assert_eq!((loaded.items, loaded.problems.len()), (Vec::new(), 1));
        assert_eq!(store.ids_of_fixes().expect("ids"), [made_fix().id]);
    }

    #[test]
    fn no_logout_takes_a_fix_away() {
        let (_dir, mut store) = temp_store();
        store.save_fix(&made_fix()).expect("save");
        store.forget_board(Copies::Delete).expect("Jira");
        store.forget_github().expect("GitHub");
        assert_eq!(store.fixes().expect("load").items, [made_fix()]);
    }
}
