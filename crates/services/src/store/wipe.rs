//! Deletes what a service told, so that nothing of it stays in the files.

use std::cell::Cell;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::{Connection, ErrorCode, OpenFlags};

use super::cache::{ACCOUNT_KIND, META_KIND, of_account};
use super::commented_prs::COMMENTED_PRS;
use super::go_back::names_of_copies;
use super::main_runs::DELETE_MAIN_RUNS;
use super::promised_stories::PROMISED_STORIES;
use super::repo_rules::REPO_RULES;
use super::rules::COMMENTS;
use super::said::{SAID, delete_all};
use super::setup_answers::DELETE_SETUP_ANSWERS;
use super::{BUSY_LIMIT, Cached, Store, StoreError, file_error, suffixed};
use crate::domain::{JiraAccount, Person, Pr, Repo, Run, Sprint, Story};
use crate::files::{self, remove_if_there};

/// What to do with the copies that upgrades left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Copies {
    /// Only their boards go. An older version can still open the log.
    KeepLog,
    Delete,
}

/// What still has to be deleted after a logout from GitHub, or once somebody else is
/// logged in there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OldGitHub {
    /// All that GitHub told.
    All,
    /// Only what is in the copies that upgrades left, and rests in the files. The
    /// database itself may hold what a new login told.
    Copies,
}

fn mark_file(database: &Path) -> PathBuf {
    suffixed(database, ".forget")
}

impl OldGitHub {
    /// Tells the next start of it, if it is still there by then.
    pub(super) fn note(self, database: &Path) -> PathBuf {
        suffixed(
            database,
            match self {
                Self::All => ".forget-github",
                Self::Copies => ".forget-github-copies",
            },
        )
    }

    /// In doubt, there is something: at worst, the next sync loads it again.
    pub(super) fn of(database: &Path) -> Option<Self> {
        let is_noted = |old: &Self| old.note(database).try_exists().unwrap_or(true);
        [Self::All, Self::Copies].into_iter().find(is_noted)
    }
}

/// Lets the next start delete the board, if it is still there by then. This is
/// a file of its own, since the database can be locked.
pub fn mark(database: &Path) -> io::Result<()> {
    create_note(&mark_file(database))
}

/// The same for all that GitHub told.
pub fn mark_github(database: &Path) -> io::Result<()> {
    create_note(&OldGitHub::All.note(database))
}

fn create_note(note: &Path) -> io::Result<()> {
    match files::create(note, "") {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

/// In doubt, there is one.
pub fn is_marked(database: &Path) -> bool {
    mark_file(database).try_exists().unwrap_or(true)
}

/// Whether the next start goes on with a logout from GitHub.
pub fn is_github_marked(database: &Path) -> bool {
    OldGitHub::of(database).is_some()
}

const DELETE: &str = "DELETE FROM cache WHERE kind IN (?1, ?2, ?3, ?4)";
/// What of the cache goes together.
type Kinds = [&'static str; 4];
const BOARD: Kinds = [Sprint::KIND, Story::KIND, META_KIND, ACCOUNT_KIND];
const GITHUB: Kinds = [Person::KIND, Repo::KIND, Pr::KIND, Run::KIND];
/// What GitHub told, or what came from it. Each row tells whose it is.
const WORDS_OF_GITHUB: [&str; 3] = [COMMENTS, COMMENTED_PRS, REPO_RULES];
/// What also goes with GitHub.
const GO_WITH_GITHUB: [&str; 4] = [COMMENTS, COMMENTED_PRS, REPO_RULES, PROMISED_STORIES];

impl Store {
    /// Deletes the whole board, such as after a logout. If another program
    /// still reads it, the rest in the files goes with the next save or start.
    pub fn forget_board(&mut self, copies: Copies) -> Result<(), StoreError> {
        // Even if this fails, the next save or start knows what to do.
        self.rest = self.rest.max(Some(copies));
        if copies == Copies::Delete
            && let Err(error) = mark(&self.path)
        {
            tracing::warn!("could not note that a board has to go: {}", error.kind());
        }
        self.conn.execute(DELETE, BOARD)?;
        self.forget_all_of_ai()?;
        self.wipe_rest()
    }

    /// Deletes all that GitHub told, such as after a logout. Of the copies that
    /// upgrades left, the rest stays: a board of Jira in them is still the user's. Only the
    /// copy can know that a board was one of issues, since an upgrade empties the database.
    pub fn forget_github(&mut self) -> Result<(), StoreError> {
        self.old_github = Some(OldGitHub::All);
        if let Err(error) = mark_github(&self.path) {
            tracing::warn!(
                "could not note that old data of GitHub has to go: {}",
                error.kind()
            );
        }
        self.finish_github_logout()
    }

    /// Does the same if GitHub told any of it to somebody else than this person. The
    /// copies count too: an upgrade empties the database, and then only they know
    /// whose it was.
    pub fn forget_github_of_others(&mut self, me: &Person) -> Result<(), StoreError> {
        let is_found = Cell::new(is_of_others(&self.conn, me).unwrap_or(true));
        let looked = self.for_each_copy(|copy| {
            if files::is_missing(copy) {
                // What is left beside it helps nobody, and nobody knows whose it is.
                return delete_copy(copy);
            }
            is_found.set(is_found.get() || is_copy_of_others(copy, me));
            Ok(())
        });
        if is_found.get() || looked.is_err() {
            self.forget_github()?;
        }
        Ok(())
    }

    /// What [`Self::forget_github`] has still to do, also from before the last start.
    pub fn old_github(&self) -> Option<OldGitHub> {
        self.old_github
    }

    /// Deletes what [`Self::forget_github`] has left. What a new login saved stays.
    pub fn finish_github_logout(&mut self) -> Result<(), StoreError> {
        let Some(old) = self.old_github else {
            return Ok(());
        };
        if old == OldGitHub::All {
            self.conn.execute(DELETE, GITHUB)?;
            self.forget_all_of_ai()?;
            self.old_github_is_replaced()?;
        }
        // First, since a copy can fail.
        let is_empty = self.empty_wal()?;
        self.clean_copies(GITHUB)?;
        if is_empty {
            let note = OldGitHub::Copies.note(&self.path);
            remove_if_there(&note).map_err(|source| file_error(&note, source))?;
            self.old_github = None;
        }
        Ok(())
    }

    /// The database has no old rows any more, so from here on they are not
    /// deleted again.
    pub(super) fn old_github_is_replaced(&mut self) -> Result<(), StoreError> {
        if self.old_github != Some(OldGitHub::All) {
            return Ok(());
        }
        for table in GO_WITH_GITHUB {
            self.conn.execute(&delete_all(table), [])?;
        }
        self.conn.execute(DELETE_SETUP_ANSWERS, [])?;
        self.conn.execute(DELETE_MAIN_RUNS, [])?;
        self.old_github = Some(OldGitHub::Copies);
        let [all, copies] = [OldGitHub::All, OldGitHub::Copies].map(|old| old.note(&self.path));
        match fs::rename(&all, copies) {
            Err(source) if source.kind() != ErrorKind::NotFound => Err(file_error(&all, source)),
            _ => Ok(()),
        }
    }

    /// Does nothing if there is no rest. The board itself has to be gone.
    pub(super) fn wipe_rest(&mut self) -> Result<(), StoreError> {
        let Some(copies) = self.rest else {
            return Ok(());
        };
        if copies == Copies::KeepLog {
            self.clean_copies(BOARD)?;
        } else {
            self.delete_copies()?;
            let mark = mark_file(&self.path);
            remove_if_there(&mark).map_err(|source| file_error(&mark, source))?;
        }
        if self.empty_wal()? {
            self.rest = None;
        }
        Ok(())
    }

    /// Moves everything into the database itself, where deleted rows are
    /// overwritten. Returns whether it could: a reader may need the old state.
    pub(super) fn empty_wal(&self) -> Result<bool, StoreError> {
        let is_empty = empty_wal(&self.conn).map_err(StoreError::from);
        is_empty.or_else(|error| {
            if error.is_locked() {
                Ok(false)
            } else {
                Err(error)
            }
        })
    }

    fn delete_copies(&self) -> Result<(), StoreError> {
        self.for_each_copy(delete_copy)
    }

    /// Deletes these kinds from all copies.
    fn clean_copies(&self, kinds: Kinds) -> Result<(), StoreError> {
        self.for_each_copy(|copy| clean_copy(copy, kinds))
    }

    /// Each upgrade left a copy of the database from before. One that fails does
    /// not keep the others.
    fn for_each_copy(
        &self,
        work: impl Fn(&Path) -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        let mut errors = Vec::new();
        let copies = names_of_copies(&self.path).map_err(|source| file_error(&self.path, source));
        for copy in copies? {
            errors.extend(delete_copy(&suffixed(&copy, ".partial")).err());
            errors.extend(work(&copy).err());
        }
        match errors.len() {
            0 => Ok(()),
            1 => Err(errors.remove(0)),
            _ => Err(StoreError::OldCopies(errors)),
        }
    }
}

fn empty_wal(conn: &Connection) -> rusqlite::Result<bool> {
    let sql = "PRAGMA wal_checkpoint(TRUNCATE)";
    let is_busy: bool = conn.query_row(sql, [], |row| row.get(0))?;
    Ok(!is_busy)
}

/// Also what is left of a copy that is gone itself.
fn delete_copy(copy: &Path) -> Result<(), StoreError> {
    for side in ["", "-wal", "-shm"] {
        let path = suffixed(copy, side);
        remove_if_there(&path).map_err(|source| StoreError::OldCopy { path, source })?;
    }
    Ok(())
}

/// Whether GitHub told anything of this to somebody else, or nobody knows to whom.
fn is_of_others(conn: &Connection, me: &Person) -> rusqlite::Result<bool> {
    // An upgrade empties the cache, but not these. Older copies don't have them.
    for table in WORDS_OF_GITHUB {
        if !conn.table_exists(None, table)? {
            continue;
        }
        let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE whose <> ?1)");
        if conn.query_row(&sql, [&me.id], |row| row.get(0))? {
            return Ok(true);
        }
    }
    let sql = "SELECT EXISTS (SELECT 1 FROM cache WHERE kind IN (?1, ?2, ?3, ?4))
        AND NOT EXISTS (SELECT 1 FROM cache WHERE kind = ?5 AND id = ?6)";
    let [a, b, c, d] = GITHUB;
    let me = me.cache_id();
    conn.query_row(sql, [a, b, c, d, Person::KIND, &me], |row| row.get(0))
}

/// In doubt, it is: at worst, the next sync loads it again.
fn is_copy_of_others(copy: &Path, me: &Person) -> bool {
    let look = || {
        let conn = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        conn.busy_timeout(BUSY_LIMIT)?;
        is_of_others(&conn, me)
    };
    // Even a look can move what is in its WAL file into the copy.
    keeping_its_date(copy, look).unwrap_or(true)
}

/// Whether GitHub told the board too. One of an account that can't be read is from a newer
/// version, so nobody knows.
fn has_issues(conn: &Connection) -> rusqlite::Result<bool> {
    let is_on_github = |account: Option<JiraAccount>| account.is_none_or(|x| x.is_on_github());
    Ok(of_account(conn, is_on_github)?.unwrap_or(false))
}

/// Deletes these kinds from a copy. What is no database holds nothing that anyone
/// can still read, so it goes. All others stay: they can have rows of the user
/// that are nowhere else.
fn clean_copy(copy: &Path, kinds: Kinds) -> Result<(), StoreError> {
    let path = copy.to_path_buf();
    if files::is_missing(copy) {
        return delete_copy(copy);
    }
    let error = match keeping_its_date(copy, || delete_kinds(copy, kinds)) {
        Ok(true) => return Ok(()),
        Ok(false) => return Err(StoreError::CopyInUse { path }),
        Err(error) => error,
    };
    match error.sqlite_error_code() {
        Some(ErrorCode::NotADatabase) => delete_copy(copy),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => {
            Err(StoreError::CopyInUse { path })
        }
        _ => Err(StoreError::OldCopy {
            path,
            source: io::Error::other(error.to_string()),
        }),
    }
}

/// The date tells which copy is the newest.
fn keeping_its_date<T>(copy: &Path, work: impl FnOnce() -> T) -> T {
    let made = copy.metadata().and_then(|about| about.modified());
    let done = work();
    if let Err(error) = made.and_then(|made| set_date(copy, made)) {
        tracing::warn!("a copy of the database lost its date: {}", error.kind());
    }
    done
}

fn set_date(copy: &Path, made: SystemTime) -> io::Result<()> {
    let file = File::options().append(true).open(copy)?;
    file.set_modified(made)
}

/// Returns whether nothing of them is left in the files. Another program that reads
/// the copy may still need it.
fn delete_kinds(copy: &Path, kinds: Kinds) -> rusqlite::Result<bool> {
    let conn = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(BUSY_LIMIT)?;
    conn.execute_batch("PRAGMA secure_delete = ON")?;
    if kinds == GITHUB && has_issues(&conn)? {
        conn.execute(DELETE, BOARD)?;
    }
    conn.execute(DELETE, kinds)?;
    conn.execute(DELETE_SETUP_ANSWERS, [])?;
    conn.execute(DELETE_MAIN_RUNS, [])?;
    let of_github = GO_WITH_GITHUB.iter().filter(|_| kinds == GITHUB);
    for table in SAID.iter().chain(of_github) {
        // Older copies don't have it.
        if conn.table_exists(None, *table)? {
            conn.execute(&delete_all(table), [])?;
        }
    }
    empty_wal(&conn)
}
