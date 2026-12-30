//! Stories whose code goes to no AI service, after cruisectl has forgotten the work on them. The
//! comments of their pull requests are still there, and such a pull request can name the story
//! by a key that the work didn't know.

use jiff::Timestamp;
use rusqlite::{Connection, params};

use super::{Store, StoreError};
use crate::domain::{JiraAccount, StoryKey};

/// They are only there for the comments, so they go with the words of GitHub.
pub(super) const PROMISED_STORIES: &str = "promised_stories";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromisedStory {
    pub story: StoryKey,
    /// Where the story is. `None` if nobody knows, so it can be on any.
    site: Option<String>,
}

impl PromisedStory {
    /// Another site can have a story with the same key.
    pub fn is_on_site_of(&self, account: Option<&JiraAccount>) -> bool {
        let site = self.site.as_ref();
        site.is_none_or(|site| account.is_some_and(|ours| ours.site.eq_ignore_ascii_case(site)))
    }
}

impl Store {
    /// If one of them can't be read, none can: it could be the one that counts.
    pub fn promised_stories(&self) -> Result<Vec<PromisedStory>, StoreError> {
        let sql = "SELECT story, site FROM promised_stories ORDER BY story, site";
        let mut query = self.conn.prepare(sql)?;
        let stories = query.query_map([], |row| {
            let site: String = row.get(1)?;
            Ok(PromisedStory {
                story: StoryKey(row.get(0)?),
                site: Some(site).filter(|site| !site.is_empty()),
            })
        })?;
        Ok(stories.collect::<Result<_, _>>()?)
    }
}

/// A task of our own is no story that a pull request can name.
pub(super) fn note(
    conn: &Connection,
    story: &StoryKey,
    account: Option<&JiraAccount>,
    now: Timestamp,
) -> Result<(), StoreError> {
    if story.own_task().is_some() {
        return Ok(());
    }
    let sql = "INSERT INTO promised_stories (story, site, kept) VALUES (?1, ?2, ?3)
        ON CONFLICT (story, site) DO UPDATE SET kept = excluded.kept";
    let site = account.map_or("", |account| &account.site).to_lowercase();
    conn.execute(sql, params![story.0, site, now.as_second()])?;
    Ok(())
}

/// Nobody can tell which pull requests are about them, so they stay as long as there is any.
pub(super) fn forget_old(conn: &Connection, oldest: i64) -> Result<(), StoreError> {
    let sql = "DELETE FROM promised_stories
        WHERE kept < ?1 AND NOT EXISTS (SELECT 1 FROM commented_prs)";
    conn.execute(sql, [oldest])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;
    use uuid::Uuid;

    use super::*;
    use crate::domain::OwnTaskKind;
    use crate::domain::samples::{account, at};
    use crate::store::CommentsOfPr;
    use crate::store::rules::tests::read;
    use crate::store::tests::temp_store;

    fn key(key: &str) -> StoryKey {
        StoryKey(key.into())
    }

    fn keep(store: &mut Store, story: &str, account: Option<&JiraAccount>) {
        store
            .keep_promise((&key(story), account), None, None, at(60))
            .expect("keep");
    }

    #[test]
    fn a_promised_story_stays_with_its_site() {
        let (_dir, mut store) = temp_store();
        let ours = account();
        let other = JiraAccount {
            site: "other.atlassian.net".into(),
            ..ours.clone()
        };
        let in_capitals = JiraAccount {
            site: ours.site.to_uppercase(),
            ..ours.clone()
        };
        keep(&mut store, "PAY-1", Some(&in_capitals));
        keep(&mut store, "PAY-1", Some(&ours));
        keep(&mut store, "PAY-2", None);

        let known = store.promised_stories().expect("load");

        let on = |account: Option<&JiraAccount>| -> Vec<&str> {
            let on = known.iter().filter(|known| known.is_on_site_of(account));
            on.map(|known| &*known.story.0).collect()
        };
        assert_eq!(on(Some(&in_capitals)), ["PAY-1", "PAY-2"]);
        assert_eq!(on(Some(&other)), ["PAY-2"]);
        assert_eq!(on(None), ["PAY-2"]);
    }

    #[test]
    fn a_task_of_our_own_is_no_promised_story() {
        let (_dir, mut store) = temp_store();
        let own = OwnTaskKind::TidyUp.key(Uuid::from_u128(7));

        keep(&mut store, &own.0, None);

        assert_eq!(store.promised_stories().expect("load"), []);
    }

    #[test]
    fn promised_stories_go_after_the_last_pull_request() {
        let year = SignedDuration::from_hours(365 * 24);
        let (_dir, mut store) = temp_store();
        keep(&mut store, "PAY-1", None);
        let count = |store: &Store| store.promised_stories().expect("load").len();

        store.forget_old_comments(at(60) + year).expect("forget");
        assert_eq!(count(&store), 1, "not old yet");
        let later = at(61) + year;
        let still_read = CommentsOfPr {
            named: Some(Vec::new()),
            read_at: later,
            ..read(&[])
        };
        store.keep_comments(&still_read).expect("save");
        store.forget_old_comments(later).expect("forget");
        assert_eq!(count(&store), 1, "a pull request can be about it");

        store
            .forget_old_comments(later + year + year)
            .expect("forget");
        assert_eq!(count(&store), 0);
    }

    #[test]
    fn a_promised_story_that_can_not_be_read_is_an_error() {
        let (_dir, mut store) = temp_store();
        keep(&mut store, "PAY-1", None);
        let damage = "UPDATE promised_stories SET story = x'ff'";
        store.conn.execute(damage, []).expect("damage");

        assert!(store.promised_stories().is_err());
    }
}
