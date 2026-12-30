//! What a pull request says about its stories. Its comments stay after it has left the list of
//! GitHub, and after cruisectl has forgotten the work on it.

use std::collections::BTreeSet;

use jiff::{SignedDuration, Timestamp};
use rusqlite::{Connection, OptionalExtension, params};

use super::cache::{parse, problems};
use super::rules::CommentsOfPr;
use super::{Store, StoreError, promised_stories};
use crate::domain::rule::CommentedPr;
use crate::domain::{JiraAccount, PrId, StoryKey};

/// It has words of GitHub, so it goes with it.
pub(super) const COMMENTED_PRS: &str = "commented_prs";
const NAMES: [&str; 2] = ["pull request with comments", "pull requests with comments"];

/// What is known about the pull requests of a repo.
#[derive(Debug)]
pub struct CommentedPrs {
    pub items: Vec<CommentedPr>,
    /// The numbers of those that nobody can read any more. A promise can have been in them.
    pub damaged: BTreeSet<u32>,
    pub problems: Vec<String>,
}

impl Store {
    /// Those of this repo that this person has read.
    pub fn commented_prs(&self, whose: &str, repo: &str) -> Result<CommentedPrs, StoreError> {
        let sql = "SELECT json, number FROM commented_prs WHERE whose = ?1 AND repo = ?2
            ORDER BY number";
        let mut query = self.conn.prepare(sql)?;
        let mut rows = query.query([whose, &repo.to_lowercase()])?;
        let (mut items, mut damaged) = (Vec::new(), BTreeSet::new());
        while let Some(row) = rows.next()? {
            match parse(row.get_ref(0)?) {
                Some(known) => items.push(known),
                None => {
                    damaged.insert(row.get(1)?);
                }
            }
        }
        Ok(CommentedPrs {
            items,
            problems: problems(damaged.len(), NAMES),
            damaged,
        })
    }

    /// The user was told that the code of this story goes to no AI service, and its work is
    /// about to be forgotten. The account is that of the story, if anybody knows it. `own` is the
    /// pull request of the work. If nobody has read it yet, it is only noted for `whose`.
    pub fn keep_promise(
        &mut self,
        (story, account): (&StoryKey, Option<&JiraAccount>),
        own: Option<&PrId>,
        whose: Option<&str>,
        now: Timestamp,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        promised_stories::note(&tx, story, account, now)?;
        let sql = "SELECT json, whose FROM commented_prs";
        let mut known: Vec<(CommentedPr, String)> = Vec::new();
        {
            let mut query = tx.prepare(sql)?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                // One that can't be read never counts again.
                known.extend(parse(row.get_ref(0)?).zip(row.get(1)?));
            }
        }
        known.retain(|(known, _)| own.is_some_and(|pr| known.is_of(pr)) || known.names(story));
        for (known, whose) in known {
            save(&tx, &whose, &known.promised(story), now)?;
        }
        if let Some((pr, whose)) = own.zip(whose)
            && saved(&tx, pr)?.is_none()
        {
            let new = CommentedPr::new(pr.clone(), None);
            save(&tx, whose, &new.promised(story), now)?;
        }
        Ok(tx.commit()?)
    }
}

/// Adds what it names by now. What it named before still counts.
pub(super) fn note(conn: &Connection, read: &CommentsOfPr) -> Result<(), StoreError> {
    still_read(conn, read)?;
    let Some(named) = &read.named else {
        return Ok(());
    };
    let now = match saved(conn, &read.pr)? {
        None => CommentedPr::new(read.pr.clone(), None).naming(named),
        Some(Some((known, whose))) => {
            let now = known.clone().naming(named);
            if now == known && whose == read.whose {
                return Ok(());
            }
            now
        }
        // A promise can be in it.
        Some(None) => return Ok(()),
    };
    save(conn, &read.whose, &now, read.read_at)
}

/// One that is still read isn't old, whether or not it names something new. That is saved only
/// once a day.
fn still_read(conn: &Connection, read: &CommentsOfPr) -> Result<(), StoreError> {
    let sql = "UPDATE commented_prs SET read = ?3 WHERE repo = ?1 AND number = ?2 AND read < ?4";
    let day_ago = read.read_at - SignedDuration::from_hours(24);
    let (repo, now) = (read.pr.repo.to_lowercase(), read.read_at.as_second());
    let row = params![repo, read.pr.number, now, day_ago.as_second()];
    conn.execute(sql, row)?;
    Ok(())
}

/// Deletes those without a comment that nobody has read since then.
pub(super) fn forget_old(conn: &Connection, oldest: i64) -> Result<(), StoreError> {
    let sql = "DELETE FROM commented_prs WHERE read < ?1 AND NOT EXISTS (
        SELECT 1 FROM review_comments AS it
        WHERE it.repo = commented_prs.repo AND it.number = commented_prs.number)";
    conn.execute(sql, [oldest])?;
    Ok(())
}

type Saved = Option<(CommentedPr, String)>;

/// `Some(None)` if it can't be read.
fn saved(conn: &Connection, pr: &PrId) -> Result<Option<Saved>, StoreError> {
    let sql = "SELECT json, whose FROM commented_prs WHERE repo = ?1 AND number = ?2";
    let saved = conn.query_row(sql, params![pr.repo.to_lowercase(), pr.number], |row| {
        let whose = row.get(1)?;
        Ok(parse(row.get_ref(0)?).map(|known| (known, whose)))
    });
    Ok(saved.optional()?)
}

fn save(
    conn: &Connection,
    whose: &str,
    known: &CommentedPr,
    read: Timestamp,
) -> Result<(), StoreError> {
    let sql = "INSERT INTO commented_prs (repo, number, whose, read, json)
        VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (repo, number)
        DO UPDATE SET whose = excluded.whose, read = excluded.read, json = excluded.json";
    let repo = known.pr.repo.to_lowercase();
    let json = serde_json::to_string(known)?;
    let row = params![repo, known.pr.number, whose, read.as_second(), json];
    conn.execute(sql, row)?;
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::domain::samples::{at, pr_id};
    use crate::store::rules::tests::{kept_comments, read};
    use crate::store::tests::temp_store;

    const ME: &str = "a1";

    fn key(key: &str) -> StoryKey {
        StoryKey(key.into())
    }

    fn naming(keys: &[&str]) -> CommentsOfPr {
        CommentsOfPr {
            named: Some(keys.iter().copied().map(key).collect()),
            ..read(&[])
        }
    }

    pub fn commented_pr() -> CommentedPr {
        CommentedPr::new(pr_id(), Some(vec![key("PAY-1"), key("UTF-8")])).promised(&key("PAY-1"))
    }

    fn known(store: &Store) -> Vec<CommentedPr> {
        let known = store.commented_prs(ME, &pr_id().repo).expect("load");
        assert_eq!(known.problems, [""; 0]);
        known.items
    }

    #[test]
    fn all_that_a_pull_request_ever_named_stays() {
        let (_dir, mut store) = temp_store();
        let unlisted = CommentsOfPr {
            named: None,
            ..read(&[])
        };
        store.keep_comments(&unlisted).expect("save");
        assert_eq!(known(&store), [], "nobody knows what it names");
        store.keep_comments(&naming(&["PAY-1"])).expect("save");
        store.keep_comments(&naming(&["PAY-2"])).expect("save");
        store.keep_comments(&unlisted).expect("save");

        let both = vec![key("PAY-1"), key("PAY-2")];
        assert_eq!(known(&store), [CommentedPr::new(pr_id(), Some(both))]);
        let other = store.commented_prs("b2", &pr_id().repo).expect("load");
        assert_eq!(other.items, []);
        let other = store.commented_prs(ME, "shop/other").expect("load");
        assert_eq!(other.items, []);
    }

    #[test]
    fn whoever_has_read_it_last_knows_what_it_names() {
        let (_dir, mut store) = temp_store();
        let read = naming(&["PAY-1"]);
        let of_other = CommentsOfPr {
            whose: "b2".into(),
            ..naming(&["PAY-1"])
        };
        store.keep_comments(&read).expect("save");

        store.keep_comments(&of_other).expect("save");

        assert_eq!(known(&store), []);
        let of_other = store.commented_prs("b2", &pr_id().repo).expect("load");
        assert_eq!(of_other.items.len(), 1);
    }

    #[test]
    fn a_promise_stays_with_each_pull_request_of_its_story() {
        let (_dir, mut store) = temp_store();
        let of = |number, keys: &[&str]| CommentsOfPr {
            pr: PrId { number, ..pr_id() },
            ..naming(keys)
        };
        for read in [of(1, &["pay-1"]), of(2, &["PAY-2"]), of(3, &[])] {
            store.keep_comments(&read).expect("save");
        }
        let [mut own, unread] = [3, 4].map(|number| PrId { number, ..pr_id() });
        // GitHub takes it for the same repo.
        own.repo = own.repo.to_uppercase();
        let story = key("PAY-1");
        let nobody = PrId {
            number: 5,
            ..pr_id()
        };
        for (own, whose) in [
            (None, Some(ME)),
            (Some(&own), None),
            (Some(&unread), Some(ME)),
            (Some(&nobody), None),
        ] {
            store
                .keep_promise((&story, None), own, whose, at(60))
                .expect("keep");
        }
        // They can be read again later.
        store.keep_comments(&of(4, &[])).expect("save");
        store.keep_comments(&of(1, &["PAY-5"])).expect("save");

        let promised: Vec<_> = known(&store)
            .into_iter()
            .map(|known| {
                (
                    known.pr.number,
                    known.stays_here.len(),
                    known.named.is_some(),
                )
            })
            .collect();
        assert_eq!(
            promised,
            [(1, 1, true), (2, 0, true), (3, 1, true), (4, 1, true)]
        );
    }

    /// A promise can be in it.
    #[test]
    fn nothing_takes_the_place_of_a_damaged_one() {
        let (_dir, mut store) = temp_store();
        store.keep_comments(&naming(&["PAY-1"])).expect("save");
        let damage = "UPDATE commented_prs SET json = 'x'";
        store.conn.execute(damage, []).expect("damage");

        store.keep_comments(&naming(&["PAY-2"])).expect("save");
        let own = pr_id();
        store
            .keep_promise((&key("PAY-1"), None), Some(&own), Some(ME), at(60))
            .expect("keep");

        let known = store.commented_prs(ME, &pr_id().repo).expect("load");
        assert_eq!((known.items.len(), known.problems.len()), (0, 1));
    }

    /// Its promise has to be there when somebody writes the first comment.
    #[test]
    fn one_that_is_still_read_stays() {
        let hours = SignedDuration::from_hours;
        let year = hours(365 * 24);
        let unlisted = CommentsOfPr {
            named: None,
            ..read(&[])
        };
        for (again, is_damaged) in [
            (naming(&["PAY-1"]), false),
            (unlisted.clone(), false),
            (unlisted, true),
        ] {
            let (_dir, mut store) = temp_store();
            store.keep_comments(&naming(&["PAY-1"])).expect("save");
            store
                .keep_promise((&key("PAY-1"), None), Some(&pr_id()), Some(ME), at(60))
                .expect("keep");
            if is_damaged {
                let damage = "UPDATE commented_prs SET json = 'x'";
                store.conn.execute(damage, []).expect("damage");
            }
            let read_at = at(60) + year;

            let again = CommentsOfPr { read_at, ..again };
            store.keep_comments(&again).expect("save");
            store.forget_old_comments(read_at + year).expect("forget");

            let known = store.commented_prs(ME, &pr_id().repo).expect("load");
            assert_eq!(known.damaged.len(), usize::from(is_damaged));
            let promised = known.items.iter().map(|known| known.stays_here.len());
            assert_eq!(promised.sum::<usize>(), usize::from(!is_damaged));

            store
                .forget_old_comments(read_at + year + hours(1))
                .expect("forget");
            let known = store.commented_prs(ME, &pr_id().repo).expect("load");
            assert_eq!((known.items.len(), known.damaged.len()), (0, 0));
        }
    }

    /// cruisectl reads a pull request every few minutes.
    #[test]
    fn that_one_was_read_is_noted_once_a_day() {
        let (_dir, mut store) = temp_store();
        let hours = SignedDuration::from_hours;
        let first = naming(&["PAY-1"]);
        store.keep_comments(&first).expect("save");
        let mut noted = |after| {
            let read_at = first.read_at + hours(after);
            let again = CommentsOfPr {
                read_at,
                ..first.clone()
            };
            store.keep_comments(&again).expect("save");
            let sql = "SELECT read FROM commented_prs";
            let read: i64 = store
                .conn
                .query_row(sql, [], |row| row.get(0))
                .expect("one");
            read == read_at.as_second()
        };

        assert_eq!([23, 25, 48, 50].map(&mut noted), [false, true, false, true]);
    }

    #[test]
    fn one_without_comments_goes_after_a_year() {
        let (_dir, mut store) = temp_store();
        let year = SignedDuration::from_hours(365 * 24);
        store.keep_comments(&naming(&["PAY-1"])).expect("save");
        store
            .forget_old_comments(at(50) + year)
            .expect("not old yet");
        assert_eq!(known(&store).len(), 1);
        let mut comments = kept_comments();
        for comment in &mut comments {
            comment.at = at(80);
        }
        store.keep_comments(&read(&comments)).expect("save");
        store.forget_old_comments(at(60) + year).expect("forget");
        assert_eq!(known(&store).len(), 1, "it still has comments");

        store.forget_old_comments(at(90) + year).expect("forget");

        assert_eq!(known(&store), []);
    }
}
