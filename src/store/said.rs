//! What an AI said about pull requests, each kind in a table of its own.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{Loaded, Store, StoreError};
use crate::domain::replies::Replies;
use crate::domain::{AboutPr, PrId, ProposedSplit, ReviewHints};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSaid<T> {
    /// Of all that the AI got, so that nobody pays twice for the same.
    pub asked: String,
    /// The ID of who was logged in to GitHub. An upgrade forgets the login, but not these.
    pub whose: Option<String>,
    pub told: AboutPr<T>,
}

/// What an AI can say about a pull request.
pub trait Said: Clone + PartialEq + Serialize + DeserializeOwned + Send + 'static {
    const TABLE: &'static str;
    /// One of them and several, for a problem.
    const NAMES: [&'static str; 2];
}

impl Said for ReviewHints {
    const TABLE: &'static str = "review_hints";
    const NAMES: [&'static str; 2] = ["hint about a pull request", "hints about pull requests"];
}

impl Said for Replies {
    const TABLE: &'static str = "prepared_replies";
    const NAMES: [&'static str; 2] = [
        "prepared answer to comments",
        "prepared answers to comments",
    ];
}

impl Said for ProposedSplit {
    const TABLE: &'static str = "proposed_splits";
    const NAMES: [&'static str; 2] = [
        "proposal to split a pull request",
        "proposals to split pull requests",
    ];
}

/// They have words of GitHub and are about a login of both services, so they go with either
/// of them.
pub(super) const SAID: [&str; 3] = [ReviewHints::TABLE, Replies::TABLE, ProposedSplit::TABLE];

impl Store {
    /// Only the last one of each pull request is kept.
    pub fn save_said<T: Said>(&mut self, said: &SavedSaid<T>) -> Result<(), StoreError> {
        let json = serde_json::to_string(said)?;
        let sql = format!(
            "INSERT INTO {} (repo, number, json) VALUES (?1, ?2, ?3)
            ON CONFLICT (repo, number) DO UPDATE SET json = ?3",
            T::TABLE
        );
        let PrId { repo, number } = &said.told.pr;
        self.conn.execute(&sql, (repo, number, json))?;
        Ok(())
    }

    pub fn forget_said<T: Said>(&mut self, pr: &PrId) -> Result<(), StoreError> {
        let sql = format!("DELETE FROM {} WHERE repo = ?1 AND number = ?2", T::TABLE);
        self.conn.execute(&sql, (&pr.repo, pr.number))?;
        Ok(())
    }

    pub fn forget_all_said<T: Said>(&mut self) -> Result<(), StoreError> {
        self.conn.execute(&delete_all(T::TABLE), [])?;
        Ok(())
    }

    /// Of every kind.
    pub(super) fn forget_all_of_ai(&mut self) -> Result<(), StoreError> {
        for table in SAID {
            self.conn.execute(&delete_all(table), [])?;
        }
        Ok(())
    }

    pub fn said<T: Said>(&self) -> Result<Loaded<SavedSaid<T>>, StoreError> {
        let sql = format!("SELECT json FROM {} ORDER BY repo, number", T::TABLE);
        let mut query = self.conn.prepare(&sql)?;
        Loaded::from_rows(query.query([])?, T::NAMES)
    }
}

pub(super) fn delete_all(table: &str) -> String {
    format!("DELETE FROM {table}")
}
