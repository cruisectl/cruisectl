//! The last run of the tests on the main branch of each repo.

use serde::{Deserialize, Serialize};

use super::{Cached, Store, StoreError};
use crate::domain::repo_check::LastRun;

/// If it gets lost, the user can run the tests again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

    pub fn is_about(&self, repo: &str) -> bool {
        self.repo.eq_ignore_ascii_case(repo)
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
            assert!(run.is_about("SHOP/pay") && !run.is_about("shop/web"));
        }
    }
}
