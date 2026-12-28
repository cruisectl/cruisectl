//! The last run of the tests on the main branch of each repo.

use std::fmt;

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use super::cache::parse;
use super::{Cached, Store, StoreError};
use crate::domain::repo_check::LastRun;

/// If it gets lost, the user can run the tests again.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedMainRun {
    repo: String,
    /// The settings that it ran with, to compare with those of another time.
    pub settings: String,
    pub run: LastRun,
}

impl SavedMainRun {
    pub fn new(repo: &str, settings: String, run: LastRun) -> Self {
        Self {
            repo: repo.to_ascii_lowercase(),
            settings,
            run,
        }
    }
}

/// A command in the settings can have a login in it, which must not get into a log.
impl fmt::Debug for SavedMainRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedMainRun")
            .field("repo", &self.repo)
            .field("run", &self.run)
            .finish_non_exhaustive()
    }
}

impl Cached for SavedMainRun {
    const KIND: &'static str = "main_run";
    const NAMES: [&'static str; 2] = ["run of the tests", "runs of the tests"];

    fn cache_id(&self) -> String {
        self.repo.clone()
    }
}

/// They have what the tests of a repo on GitHub wrote.
pub(super) const DELETE_MAIN_RUNS: &str = "DELETE FROM cache WHERE kind = 'main_run'";

impl Store {
    /// In the place of the one before of the same repo.
    pub fn save_main_run(&mut self, run: &SavedMainRun) -> Result<(), StoreError> {
        let json = serde_json::to_string(run)?;
        let sql = "INSERT INTO cache (kind, id, json) VALUES (?1, ?2, ?3)
            ON CONFLICT (kind, id) DO UPDATE SET json = ?3";
        let kind = SavedMainRun::KIND;
        self.conn.execute(sql, [kind, &run.cache_id(), &json])?;
        Ok(())
    }

    /// The run of this repo. One of another repo that can't be read says nothing about it.
    pub fn load_main_run(&self, repo: &str) -> Result<Option<SavedMainRun>, StoreError> {
        let sql = "SELECT json FROM cache WHERE kind = ?1 AND id = ?2";
        let id = repo.to_ascii_lowercase();
        let run = self
            .conn
            .query_row(sql, [SavedMainRun::KIND, &id], |row| {
                Ok(parse::<SavedMainRun>(row.get_ref(0)?))
            })
            .optional()?;
        run.map(|run| run.ok_or(StoreError::DamagedMainRun))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::samples::last_run;
    use crate::store::tests::temp_store;

    #[test]
    fn only_the_last_run_of_a_repo_is_kept() {
        let (_dir, mut store) = temp_store();
        let other = SavedMainRun::new("shop/web", String::new(), last_run());
        store.save_main_run(&other).expect("save");
        for settings in ["first", "second"] {
            let run = SavedMainRun::new("Shop/Pay", settings.into(), last_run());
            store.save_main_run(&run).expect("save");
            let known: Vec<SavedMainRun> = store.load().expect("load").items;
            assert_eq!(known, [other.clone(), run.clone()]);
            assert_eq!(store.load_main_run("SHOP/pay").expect("load"), Some(run));
        }
        assert_eq!(store.load_main_run("shop/gone").expect("load"), None);
    }

    #[test]
    fn a_damaged_run_counts_only_for_its_own_repo() {
        let (_dir, mut store) = temp_store();
        let run = SavedMainRun::new("shop/web", String::new(), last_run());
        store.save_main_run(&run).expect("save");
        let sql = "INSERT INTO cache (kind, id, json) VALUES ('main_run', 'shop/pay', '{}')";
        store.conn.execute(sql, []).expect("a row");
        assert_eq!(store.load_main_run("shop/web").expect("load"), Some(run));
        let damaged = store.load_main_run("Shop/Pay");
        assert!(matches!(damaged, Err(StoreError::DamagedMainRun)));
    }

    #[test]
    fn the_settings_of_a_run_get_into_no_log() {
        let settings = r#"{"test":"KEY=made-up npm test"}"#;
        let run = SavedMainRun::new("shop/web", settings.into(), last_run());
        let shown = format!("{run:?}");
        assert!(
            shown.contains("shop/web") && !shown.contains("made-up"),
            "{shown}"
        );
    }
}
