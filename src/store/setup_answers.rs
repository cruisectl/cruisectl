//! What the user said to the setup that a repo suggests.

use serde::{Deserialize, Serialize};

use super::{Cached, Store, StoreError};

/// If it gets lost, the suggestion comes again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSetupAnswer {
    repo: String,
    /// The command that they took over. `None` if they want no suggestion.
    pub taken: Option<String>,
    /// Another one that they took over earlier. It can still be the one in the settings, as
    /// long as nobody knows that `taken` got there.
    #[serde(default)]
    before: Option<String>,
}

impl SavedSetupAnswer {
    pub fn new(repo: &str, taken: Option<String>) -> Self {
        Self {
            repo: repo.to_ascii_lowercase(),
            taken,
            before: None,
        }
    }

    /// The same, while the settings still have `now`. Only what the user took over from the
    /// repo counts, as the answer before this one knows it.
    #[must_use]
    pub fn after(self, last: Option<&Self>, now: Option<&str>) -> Self {
        let now = now.filter(|now| last.is_some_and(|last| last.took_over(now)));
        Self {
            before: now.map(Into::into),
            ..self
        }
    }

    /// Whether this command of the settings came from the repo, and not from the user.
    pub fn took_over(&self, command: &str) -> bool {
        let mut known = [&self.taken, &self.before].into_iter().flatten();
        known.any(|known| known == command)
    }

    pub fn is_about(&self, repo: &str) -> bool {
        self.repo.eq_ignore_ascii_case(repo)
    }
}

impl Cached for SavedSetupAnswer {
    const KIND: &'static str = "setup_answer";
    const NAMES: [&'static str; 2] = ["answer about a setup", "answers about setups"];

    fn cache_id(&self) -> String {
        self.repo.clone()
    }
}

/// They have words of GitHub.
pub(super) const DELETE_SETUP_ANSWERS: &str = "DELETE FROM cache WHERE kind = 'setup_answer'";

impl Store {
    /// In the place of the one before about the same repo.
    pub fn save_setup_answer(&mut self, answer: &SavedSetupAnswer) -> Result<(), StoreError> {
        let json = serde_json::to_string(answer)?;
        let sql = "INSERT INTO cache (kind, id, json) VALUES (?1, ?2, ?3)
            ON CONFLICT (kind, id) DO UPDATE SET json = ?3";
        let kind = SavedSetupAnswer::KIND;
        self.conn.execute(sql, [kind, &answer.cache_id(), &json])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::temp_store;

    fn known(store: &Store) -> Vec<SavedSetupAnswer> {
        store.load().expect("load").items
    }

    #[test]
    fn the_last_answer_about_a_repo_counts() {
        let (_dir, mut store) = temp_store();
        let other = SavedSetupAnswer::new("shop/web", None);
        store.save_setup_answer(&other).expect("save");
        for taken in [Some("npm ci".to_string()), None, Some("make".into())] {
            let answer = SavedSetupAnswer::new("Shop/Pay", taken);
            store.save_setup_answer(&answer).expect("save");
            assert_eq!(known(&store), [other.clone(), answer.clone()]);
            assert!(answer.is_about("shop/pay") && answer.is_about("SHOP/pay"));
        }
    }
}
