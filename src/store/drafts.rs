//! Reviews that the user has not sent yet, one for each pull request, and their notes on each
//! work folder.

use rusqlite::Connection;

use super::{Loaded, Store, StoreError};
use crate::domain::{NotedBranch, NotesOf, PrId, ReviewDraft};

/// The notes on this as they are now, `None` if they go: after they were sent, or if the user
/// throws them away.
pub type DraftChange = (NotesOf, Option<ReviewDraft>);

impl Store {
    /// All of them or none. Notes that move from a work folder to its pull request are never
    /// at both places, and never at none.
    pub fn save_drafts(&mut self, changes: &[DraftChange]) -> Result<(), StoreError> {
        let transaction = self.conn.transaction()?;
        for (of, draft) in changes {
            match draft {
                Some(draft) => save(&transaction, of, &serde_json::to_string(draft)?)?,
                None => delete(&transaction, of)?,
            }
        }
        Ok(transaction.commit()?)
    }

    pub fn drafts(&self) -> Result<Loaded<ReviewDraft>, StoreError> {
        let sql = "SELECT json FROM (
                SELECT 0 AS kind, repo, number AS at, json FROM review_drafts
                UNION ALL SELECT 1, repo, branch, json FROM folder_notes
            ) ORDER BY kind, repo, at";
        let mut query = self.conn.prepare(sql)?;
        Loaded::from_rows(query.query([])?, ["review draft", "review drafts"])
    }
}

fn save(conn: &Connection, of: &NotesOf, json: &str) -> Result<(), StoreError> {
    match of {
        NotesOf::Pr(PrId { repo, number }) => {
            let sql = "INSERT INTO review_drafts (repo, number, json) VALUES (?1, ?2, ?3)
                ON CONFLICT (repo, number) DO UPDATE SET json = ?3";
            conn.execute(sql, (repo, number, json))?;
        }
        NotesOf::Folder(NotedBranch { repo, branch }) => {
            let sql = "INSERT INTO folder_notes (repo, branch, json) VALUES (?1, ?2, ?3)
                ON CONFLICT (repo, branch) DO UPDATE SET json = ?3";
            conn.execute(sql, (repo, branch, json))?;
        }
    }
    Ok(())
}

fn delete(conn: &Connection, of: &NotesOf) -> Result<(), StoreError> {
    match of {
        NotesOf::Pr(PrId { repo, number }) => {
            let sql = "DELETE FROM review_drafts WHERE repo = ?1 AND number = ?2";
            conn.execute(sql, (repo, number))?;
        }
        NotesOf::Folder(NotedBranch { repo, branch }) => {
            let sql = "DELETE FROM folder_notes WHERE repo = ?1 AND branch = ?2";
            conn.execute(sql, (repo, branch))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::samples::{folder_notes, pr_id, review_draft};
    use crate::store::tests::temp_store;

    fn kept(draft: &ReviewDraft) -> DraftChange {
        (draft.of.clone(), Some(draft.clone()))
    }

    fn known(store: &Store) -> Vec<ReviewDraft> {
        store.drafts().expect("load").items
    }

    #[test]
    fn a_draft_stays_until_it_is_deleted() {
        let (_dir, mut store) = temp_store();
        let number = 99;
        let pr = PrId { number, ..pr_id() };
        let other_branch = NotedBranch {
            repo: pr_id().repo,
            branch: "PAY-159-other".into(),
        };
        let other = |of: NotesOf, draft: ReviewDraft| ReviewDraft { of, ..draft };
        let changed = |draft: ReviewDraft| ReviewDraft {
            body: "One more thing.".into(),
            ..draft
        };
        for (first, second) in [
            (review_draft(), other(pr.into(), review_draft())),
            (
                folder_notes(),
                other(NotesOf::Folder(other_branch), folder_notes()),
            ),
        ] {
            let changed = changed(first.clone());
            for draft in [&first, &second, &changed] {
                store.save_drafts(&[kept(draft)]).expect("save");
            }
            assert_eq!(known(&store), [changed, second.clone()]);

            store.save_drafts(&[(first.of, None)]).expect("delete");
            assert_eq!(known(&store), std::slice::from_ref(&second));
            store.save_drafts(&[(second.of, None)]).expect("delete");
        }
    }

    #[test]
    fn notes_move_as_a_whole_or_not_at_all() {
        let (_dir, mut store) = temp_store();
        store.save_drafts(&[kept(&folder_notes())]).expect("save");
        let moved = ReviewDraft {
            of: pr_id().into(),
            ..folder_notes()
        };
        let moves = [(folder_notes().of, None), kept(&moved)];
        let full = "CREATE TRIGGER full BEFORE INSERT ON review_drafts
            BEGIN SELECT RAISE(ABORT, 'full'); END";
        store.conn.execute_batch(full).expect("trigger");

        assert!(store.save_drafts(&moves).is_err());
        assert_eq!(known(&store), [folder_notes()]);

        store.conn.execute_batch("DROP TRIGGER full").expect("gone");
        store.save_drafts(&moves).expect("save");
        assert_eq!(known(&store), [moved]);
    }
}
