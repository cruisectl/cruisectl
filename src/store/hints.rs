//! What an AI said to a reviewer about pull requests.

use serde::{Deserialize, Serialize};

use super::{Loaded, Store, StoreError};
use crate::domain::{KnownHints, PrId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedHints {
    /// Of all that the AI got, so that nobody pays twice for the same.
    pub asked: String,
    /// The ID of who was logged in to GitHub. An upgrade forgets the login, but not these.
    pub whose: Option<String>,
    pub told: KnownHints,
}

impl Store {
    /// Only the last ones of each pull request are kept.
    pub fn save_hints(&mut self, hints: &SavedHints) -> Result<(), StoreError> {
        let json = serde_json::to_string(hints)?;
        let sql = "INSERT INTO review_hints (repo, number, json) VALUES (?1, ?2, ?3)
            ON CONFLICT (repo, number) DO UPDATE SET json = ?3";
        let PrId { repo, number } = &hints.told.pr;
        self.conn.execute(sql, (repo, number, json))?;
        Ok(())
    }

    pub fn forget_hints(&mut self, pr: &PrId) -> Result<(), StoreError> {
        let sql = "DELETE FROM review_hints WHERE repo = ?1 AND number = ?2";
        self.conn.execute(sql, (&pr.repo, pr.number))?;
        Ok(())
    }

    pub fn forget_all_hints(&mut self) -> Result<(), StoreError> {
        self.conn.execute(DELETE_HINTS, [])?;
        Ok(())
    }

    pub fn hints(&self) -> Result<Loaded<SavedHints>, StoreError> {
        let sql = "SELECT json FROM review_hints ORDER BY repo, number";
        let mut query = self.conn.prepare(sql)?;
        let names = ["hint about a pull request", "hints about pull requests"];
        Loaded::from_rows(query.query([])?, names)
    }
}

/// They have words of GitHub and of Jira, so they go with either of them.
pub(super) const HINTS: &str = "review_hints";
pub(super) const DELETE_HINTS: &str = "DELETE FROM review_hints";
