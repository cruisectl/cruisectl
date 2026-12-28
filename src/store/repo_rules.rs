//! What an AI has suggested as rules for a repo, and what the user didn't want.

use serde::{Deserialize, Serialize};

use super::{Loaded, Store, StoreError};
use crate::domain::rule::RepoRules;

const NAMES: [&str; 2] = ["list of rules for a repo", "lists of rules for a repo"];
/// It has words of GitHub, so it goes with it.
pub(super) const REPO_RULES: &str = "repo_rules";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedRules {
    /// The ID of who was logged in to GitHub.
    pub whose: String,
    pub repo: String,
    /// Stands for all that the AI got for its answer, so that nobody pays twice for the same.
    pub asked: Option<String>,
    pub rules: RepoRules,
}

impl SavedRules {
    /// GitHub doesn't tell `shop/pay` from `Shop/Pay`.
    pub fn is_of(&self, repo: &str) -> bool {
        self.repo.eq_ignore_ascii_case(repo)
    }
}

impl Store {
    pub fn save_rules(&mut self, saved: &SavedRules) -> Result<(), StoreError> {
        let json = serde_json::to_string(saved)?;
        let sql = "INSERT INTO repo_rules (whose, repo, json) VALUES (?1, ?2, ?3)
            ON CONFLICT (whose, repo) DO UPDATE SET json = ?3";
        let repo = saved.repo.to_lowercase();
        self.conn.execute(sql, (&saved.whose, repo, json))?;
        Ok(())
    }

    pub fn forget_all_rules(&mut self) -> Result<(), StoreError> {
        self.conn.execute("DELETE FROM repo_rules", [])?;
        Ok(())
    }

    pub fn rules(&self) -> Result<Loaded<SavedRules>, StoreError> {
        let sql = "SELECT json FROM repo_rules ORDER BY whose, repo";
        let mut query = self.conn.prepare(sql)?;
        Loaded::from_rows(query.query([])?, NAMES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::samples::repo_rules;
    use crate::store::tests::temp_store;

    fn saved(whose: &str, repo: &str) -> SavedRules {
        SavedRules {
            whose: whose.into(),
            repo: repo.into(),
            asked: Some("5ca1ab1e".into()),
            rules: repo_rules(),
        }
    }

    #[test]
    fn each_repo_of_a_login_has_one_list() {
        let (_dir, mut store) = temp_store();
        let mut newer = saved("a1", "shop/pay");
        newer.rules.answer = None;
        for one in [
            &saved("a1", "Shop/Pay"),
            &newer,
            &saved("a1", "shop/web"),
            &saved("b2", "shop/pay"),
        ] {
            store.save_rules(one).expect("save");
        }
        let all = store.rules().expect("load");
        assert_eq!(all.problems, [""; 0]);
        assert_eq!(
            all.items,
            [newer, saved("a1", "shop/web"), saved("b2", "shop/pay")]
        );

        store.forget_all_rules().expect("forget");
        assert_eq!(store.rules().expect("load").items, []);
    }
}
