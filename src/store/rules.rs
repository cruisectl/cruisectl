//! Comments of reviews, from which rules for a repo can come later.

use std::collections::HashSet;

use jiff::{SignedDuration, Timestamp};
use rusqlite::{OptionalExtension, Transaction, params};

use super::cache::{parse, problems};
use super::{Loaded, Store, StoreError, commented_prs, promised_stories};
use crate::domain::rule::{CommentSourceId, KeptComment};
use crate::domain::{PrId, StoryKey};

/// The code of older ones has mostly changed since. Counted from when they were written.
const KEPT: SignedDuration = SignedDuration::from_hours(365 * 24);
/// Of one repo, the newest ones. An AI gets fewer, but not all of them count.
const MOST: usize = 1_000;
const REMARK: &str = "remark";
const NAMES: [&str; 2] = ["comment of a review", "comments of reviews"];

/// What was read of one pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentsOfPr {
    /// The ID of who was logged in to GitHub.
    pub whose: String,
    pub pr: PrId,
    pub comments: Vec<KeptComment>,
    /// Whether these are all that people and bots have written there. Then the others were
    /// deleted on GitHub, and go here too.
    pub is_whole: bool,
    /// All that looks like the key of a story in the pull request. `None` if nobody knows, such
    /// as for one that has left the list of GitHub.
    pub named: Option<Vec<StoryKey>>,
    pub read_at: Timestamp,
}

impl Store {
    pub fn keep_comments(&mut self, read: &CommentsOfPr) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        let oldest = (read.read_at - KEPT).as_second();
        let repo = read.pr.repo.to_lowercase();
        commented_prs::note(&tx, read)?;
        let recent = read.comments.iter();
        let recent = recent.filter(|comment| comment.at.as_second() >= oldest);
        if read.is_whole {
            delete_others(&tx, &repo, read)?;
        }
        for comment in recent {
            let (kind, id) = names(&comment.from.id);
            let sql = "SELECT json FROM review_comments
                WHERE repo = ?1 AND number = ?2 AND kind = ?3 AND id = ?4";
            let place = params![repo, read.pr.number, kind, id];
            let before = tx
                .prepare_cached(sql)?
                .query_row(place, |row| Ok(parse(row.get_ref(0)?)))
                .optional()?;
            let comment = match before.flatten() {
                Some(before) => comment.clone().with_hands_of(before),
                None => comment.clone(),
            };
            // An open page is read again and again, so only what is new is written.
            tx.execute(
                "INSERT INTO review_comments (repo, number, kind, id, whose, at, kept, json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (repo, number, kind, id)
                 DO UPDATE SET whose = excluded.whose, at = excluded.at, json = excluded.json
                 WHERE whose <> excluded.whose OR json <> excluded.json",
                params![
                    repo,
                    read.pr.number,
                    kind,
                    id,
                    read.whose,
                    comment.at.as_second(),
                    read.read_at.as_millisecond(),
                    serde_json::to_string(&comment)?,
                ],
            )?;
        }
        let most = i64::try_from(MOST).unwrap_or(i64::MAX);
        tx.execute(
            "DELETE FROM review_comments WHERE rowid IN (
                SELECT rowid FROM review_comments WHERE repo = ?1
                ORDER BY at DESC, rowid DESC LIMIT -1 OFFSET ?2)",
            params![repo, most],
        )?;
        Ok(tx.commit()?)
    }

    /// Deletes those of any repo that are too old by now.
    pub fn forget_old_comments(&mut self, now: Timestamp) -> Result<(), StoreError> {
        let oldest = (now - KEPT).as_second();
        let sql = "DELETE FROM review_comments WHERE at < ?1";
        self.conn.execute(sql, [oldest])?;
        commented_prs::forget_old(&self.conn, oldest)?;
        promised_stories::forget_old(&self.conn, oldest)
    }

    /// Those of this repo that this person has read, the oldest first, each with when it was
    /// kept for the first time.
    pub fn kept_comments(
        &self,
        whose: &str,
        repo: &str,
    ) -> Result<Loaded<(KeptComment, Timestamp)>, StoreError> {
        let sql = "SELECT json, kept FROM review_comments WHERE whose = ?1 AND repo = ?2
            ORDER BY at, rowid";
        let mut query = self.conn.prepare(sql)?;
        let mut rows = query.query([whose, &repo.to_lowercase()])?;
        let (mut items, mut unread) = (Vec::new(), 0);
        while let Some(row) = rows.next()? {
            let kept = Timestamp::from_millisecond(row.get(1)?).ok();
            match parse(row.get_ref(0)?).zip(kept) {
                Some(comment) => items.push(comment),
                None => unread += 1,
            }
        }
        let problems = problems(unread, NAMES);
        Ok(Loaded { items, problems })
    }
}

/// The kind of a comment and its ID there.
fn names(id: &CommentSourceId) -> (&'static str, &str) {
    match id {
        CommentSourceId::Remark(id) => (REMARK, &id.0),
        CommentSourceId::Finding(id) => ("finding", &id.0),
    }
}

/// What was there before and isn't any more. GitHub doesn't know the findings of our own
/// reviewer.
fn delete_others(tx: &Transaction<'_>, repo: &str, read: &CommentsOfPr) -> Result<(), StoreError> {
    let sql = "SELECT id FROM review_comments WHERE repo = ?1 AND number = ?2 AND kind = ?3";
    let mut known = tx.prepare(sql)?;
    let known = known.query_map(params![repo, read.pr.number, REMARK], |row| row.get(0))?;
    let known = known.collect::<Result<Vec<String>, _>>()?;
    let ids = read.comments.iter().map(|comment| names(&comment.from.id));
    let ids: HashSet<_> = ids.collect();
    let sql =
        "DELETE FROM review_comments WHERE repo = ?1 AND number = ?2 AND kind = ?3 AND id = ?4";
    for id in known
        .iter()
        .filter(|id| !ids.contains(&(REMARK, id.as_str())))
    {
        tx.execute(sql, params![repo, read.pr.number, REMARK, id])?;
    }
    Ok(())
}

/// They are words of GitHub, so they go with it. So do the findings, which can quote it.
pub(super) const COMMENTS: &str = "review_comments";

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::domain::review::Said;
    use crate::domain::rule::{CommentHand, CommentHands, CommentSource};
    use crate::domain::samples::{alex, at, pr_id};
    use crate::domain::work::FindingId;
    use crate::domain::{FilePlace, RemarkId};
    use crate::store::tests::temp_store;

    const ME: &str = "a1";

    fn remark(pr: &PrId, id: &str, second: i64) -> KeptComment {
        KeptComment {
            from: CommentSource {
                pr: pr.clone(),
                id: CommentSourceId::Remark(RemarkId(id.into())),
            },
            words: Said::of("Don't read the clock here.").expect("words"),
            place: Some(FilePlace {
                path: "src/engine.rs".into(),
                line: Some(7),
            }),
            at: at(second),
            is_rejected: false,
            hands: CommentHands::Known {
                author: CommentHand {
                    who: alex(),
                    is_bot: false,
                },
                others: Vec::new(),
            },
        }
    }

    fn finding(second: i64) -> KeptComment {
        let mut comment = remark(&pr_id(), "", second);
        comment.from.id = CommentSourceId::Finding(FindingId("5ca1ab1e".into()));
        KeptComment {
            hands: CommentHands::OwnReviewer,
            ..comment
        }
    }

    /// One of each form that is saved.
    pub fn kept_comments() -> [KeptComment; 3] {
        let unknown = KeptComment {
            hands: CommentHands::Unknown,
            place: None,
            is_rejected: true,
            ..remark(&pr_id(), "b", 2)
        };
        let mut known = remark(&pr_id(), "a", 1);
        if let CommentHands::Known { others, .. } = &mut known.hands {
            others.push(CommentHand {
                who: alex(),
                is_bot: true,
            });
        }
        [known, unknown, finding(3)]
    }

    pub fn read(comments: &[KeptComment]) -> CommentsOfPr {
        CommentsOfPr {
            whose: ME.into(),
            pr: pr_id(),
            comments: comments.to_vec(),
            is_whole: true,
            named: Some(Vec::new()),
            read_at: at(50),
        }
    }

    fn known(store: &Store) -> Vec<KeptComment> {
        let loaded = store.kept_comments(ME, &pr_id().repo).expect("load");
        assert_eq!(loaded.problems, [""; 0]);
        loaded
            .items
            .into_iter()
            .map(|(comment, _)| comment)
            .collect()
    }

    #[test]
    fn comments_are_kept_with_when_they_were_first_read() {
        let (_dir, mut store) = temp_store();
        store.keep_comments(&read(&kept_comments())).expect("save");
        let again = CommentsOfPr {
            read_at: at(60),
            ..read(&kept_comments())
        };
        store.keep_comments(&again).expect("save");

        let kept = store.kept_comments(ME, &pr_id().repo).expect("load").items;

        assert_eq!(kept, kept_comments().map(|comment| (comment, at(50))));
    }

    #[test]
    fn a_comment_that_changed_is_kept_as_it_is_now() {
        let (_dir, mut store) = temp_store();
        let old = remark(&pr_id(), "a", 1);
        let new = KeptComment {
            words: Said::of("Read it in the engine.").expect("words"),
            is_rejected: true,
            ..old.clone()
        };
        store.keep_comments(&read(&[old])).expect("save");
        let later = CommentsOfPr {
            read_at: at(60),
            ..read(slice(&new))
        };
        store.keep_comments(&later).expect("save");

        let kept = store.kept_comments(ME, &pr_id().repo).expect("load").items;
        assert_eq!(kept, [(new, at(50))], "it is known for as long as before");
    }

    /// Its pull request can leave the list, and then nobody knows who can be in it.
    #[test]
    fn whose_words_a_comment_has_stays_known() {
        let (_dir, mut store) = temp_store();
        let mut known_hands = remark(&pr_id(), "a", 1);
        if let CommentHands::Known { author, .. } = &mut known_hands.hands {
            author.is_bot = true;
        }
        let unknown = KeptComment {
            hands: CommentHands::Unknown,
            ..known_hands.clone()
        };
        store.keep_comments(&read(slice(&unknown))).expect("save");
        assert_eq!(known(&store), slice(&unknown));
        store
            .keep_comments(&read(slice(&known_hands)))
            .expect("save");
        assert_eq!(known(&store), slice(&known_hands));

        store.keep_comments(&read(slice(&unknown))).expect("save");

        assert_eq!(known(&store), [known_hands]);
    }

    fn slice(comment: &KeptComment) -> &[KeptComment] {
        std::slice::from_ref(comment)
    }

    #[test]
    fn a_comment_that_was_deleted_on_github_goes_here_too() {
        let other_pr = PrId {
            number: 99,
            ..pr_id()
        };
        let other = remark(&other_pr, "c", 4);
        let of_other = CommentsOfPr {
            pr: other_pr,
            ..read(slice(&other))
        };
        let [a, b, finding] = kept_comments();
        let (_dir, mut store) = temp_store();
        store.keep_comments(&read(&kept_comments())).expect("save");
        store.keep_comments(&of_other).expect("save");

        let cut = CommentsOfPr {
            is_whole: false,
            ..read(slice(&b))
        };
        store.keep_comments(&cut).expect("save");
        let all = [a, b.clone(), finding.clone(), other.clone()];
        assert_eq!(
            known(&store),
            all,
            "it can be in the part that nobody has read"
        );

        store.keep_comments(&read(slice(&b))).expect("save");
        assert_eq!(known(&store), [b, finding, other]);
    }

    /// GitHub doesn't tell them apart either.
    #[test]
    fn a_repo_is_the_same_in_other_letters() {
        let (_dir, mut store) = temp_store();
        let loud = PrId {
            repo: pr_id().repo.to_uppercase(),
            ..pr_id()
        };
        store
            .keep_comments(&read(&[remark(&pr_id(), "a", 1)]))
            .expect("save");
        let now = remark(&loud, "a", 1);
        let again = CommentsOfPr {
            pr: loud.clone(),
            ..read(slice(&now))
        };
        store.keep_comments(&again).expect("save");

        assert_eq!(known(&store), slice(&now));
        let kept = store.kept_comments(ME, &loud.repo).expect("load").items;
        assert_eq!(kept.len(), 1);
        let kept = store.kept_comments(ME, "shop/other").expect("load").items;
        assert_eq!(kept, []);
    }

    #[test]
    fn what_somebody_else_has_read_is_not_told() {
        let (_dir, mut store) = temp_store();
        store.keep_comments(&read(&kept_comments())).expect("save");

        let kept = store.kept_comments("b2", &pr_id().repo).expect("load");

        assert_eq!((kept.items, kept.problems), (Vec::new(), Vec::new()));
    }

    #[test]
    fn a_comment_goes_a_year_after_it_was_written() {
        let (_dir, mut store) = temp_store();
        let [old, new] = [("a", 1), ("b", 3)].map(|(id, second)| remark(&pr_id(), id, second));
        store
            .keep_comments(&read(&[old.clone(), new.clone()]))
            .expect("save");

        store.forget_old_comments(at(2) + KEPT).expect("forget");
        assert_eq!(known(&store), slice(&new));

        let late = CommentsOfPr {
            read_at: at(2) + KEPT,
            ..read(&[old, new.clone()])
        };
        store.keep_comments(&late).expect("save");
        assert_eq!(known(&store), slice(&new));
    }

    #[test]
    fn only_the_newest_comments_of_a_repo_are_kept() {
        let (_dir, mut store) = temp_store();
        let of = |repo: &str, count: i64| -> CommentsOfPr {
            let pr = PrId {
                repo: repo.into(),
                ..pr_id()
            };
            let all = (1..=count).rev();
            let all = all.map(|second| remark(&pr, &format!("{second:04}"), second));
            CommentsOfPr {
                comments: all.collect(),
                pr: pr.clone(),
                read_at: at(5_000),
                ..read(&[])
            }
        };
        let most = i64::try_from(MOST).expect("a small number");
        store.keep_comments(&of("shop/other", 1)).expect("save");
        store
            .keep_comments(&of("shop/pay", most + 2))
            .expect("save");

        let kept = known(&store);

        assert_eq!(kept.len(), MOST);
        assert_eq!((kept[0].at, kept[MOST - 1].at), (at(3), at(most + 2)));
        let other = store.kept_comments(ME, "shop/other").expect("load").items;
        assert_eq!(other.len(), 1);
    }

    #[test]
    fn a_comment_that_can_not_be_read_is_a_problem() {
        let (_dir, mut store) = temp_store();
        store.keep_comments(&read(&kept_comments())).expect("save");
        let damage = "UPDATE review_comments SET json = 'x' WHERE kind = 'finding'";
        store.conn.execute(damage, []).expect("damage");

        let kept = store.kept_comments(ME, &pr_id().repo).expect("load");

        assert_eq!(kept.items.len(), 2);
        let problem = "Could not read 1 comment of a review, so it was skipped.";
        assert_eq!(kept.problems, [problem]);
    }

    /// An open page reads the same again and again.
    #[test]
    fn nothing_is_written_if_nothing_is_new() {
        let (_dir, mut store) = temp_store();
        store.keep_comments(&read(&kept_comments())).expect("save");
        let before = store.conn.total_changes();
        assert_eq!(known(&store), kept_comments());

        store.keep_comments(&read(&kept_comments())).expect("save");

        assert_eq!(store.conn.total_changes(), before);
    }
}
