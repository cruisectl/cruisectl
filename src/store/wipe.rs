//! Deletes what a service told, so that nothing of it stays in the files.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use super::cache::{ACCOUNT_KIND, META_KIND};
use super::{
    BUSY_LIMIT, Cached, Store, StoreError, file_error, is_damaged, suffixed, user_version,
};
use crate::domain::{Person, Pr, Repo, Run, Sprint, Story};
use crate::files;

/// What to do with the copies that upgrades left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Copies {
    /// Only their boards go. An older version can still open the log.
    KeepLog,
    Delete,
}

fn mark_file(database: &Path) -> PathBuf {
    suffixed(database, ".forget")
}

/// Lets the next start delete the board, if it is still there by then. This is
/// a file of its own, since the database can be locked.
pub fn mark(database: &Path) -> io::Result<()> {
    match files::create(&mark_file(database), "") {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

/// In doubt, there is one.
pub fn is_marked(database: &Path) -> bool {
    mark_file(database).try_exists().unwrap_or(true)
}

fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

const DELETE: &str = "DELETE FROM cache WHERE kind IN (?1, ?2, ?3, ?4)";
/// What of the cache goes together.
type Kinds = [&'static str; 4];
const BOARD: Kinds = [Sprint::KIND, Story::KIND, META_KIND, ACCOUNT_KIND];
const GITHUB: Kinds = [Person::KIND, Repo::KIND, Pr::KIND, Run::KIND];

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
        self.wipe_rest()
    }

    /// Deletes all that GitHub told, such as after a logout. Of the copies that
    /// upgrades left, the rest stays: the board in them is still the user's.
    pub fn forget_github(&mut self) -> Result<(), StoreError> {
        // The next start doesn't know of a logout. If this ends in the middle, it
        // still shows the pull requests, so the user sees that something is left.
        let cleaned = self.clean_copies(GITHUB);
        self.conn.execute(DELETE, GITHUB)?;
        self.empty_wal()?;
        cleaned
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

    /// Deletes these kinds from all copies, and a copy where that isn't possible.
    fn clean_copies(&self, kinds: Kinds) -> Result<(), StoreError> {
        self.for_each_copy(|copy| {
            if is_without(copy, kinds)? {
                Ok(())
            } else {
                delete_copy(copy)
            }
        })
    }

    /// Each upgrade left a copy of the database from before. One that fails does
    /// not keep the others. Returns the first error.
    fn for_each_copy(
        &self,
        work: impl Fn(&Path) -> Result<(), StoreError>,
    ) -> Result<(), StoreError> {
        let mut done = Ok(());
        for version in 1..=user_version(&self.conn)? {
            let copy = suffixed(&self.path, &format!(".before-v{version}"));
            let half = suffixed(&copy, ".partial");
            done = done.and(delete_copy(&half)).and(work(&copy));
        }
        done
    }
}

fn empty_wal(conn: &Connection) -> rusqlite::Result<bool> {
    let sql = "PRAGMA wal_checkpoint(TRUNCATE)";
    let is_busy: bool = conn.query_row(sql, [], |row| row.get(0))?;
    Ok(!is_busy)
}

fn delete_copy(copy: &Path) -> Result<(), StoreError> {
    for side in ["", "-wal", "-shm"] {
        let path = suffixed(copy, side);
        remove_if_there(&path).map_err(|source| StoreError::OldCopy { path, source })?;
    }
    Ok(())
}

/// Deletes these kinds from a copy. Returns whether it could: what is no database
/// holds nothing that anyone can still read.
fn is_without(copy: &Path, kinds: Kinds) -> Result<bool, StoreError> {
    if !copy.exists() {
        return Ok(true);
    }
    match clean_copy(copy, kinds) {
        Ok(is_empty) => Ok(is_empty),
        Err(error) if is_damaged(&error) => Ok(false),
        Err(error) => Err(copy_error(copy, error)),
    }
}

/// One that is only locked may work soon. Of any other, the user needs the name.
fn copy_error(copy: &Path, error: rusqlite::Error) -> StoreError {
    let text = error.to_string();
    let error = StoreError::from(error);
    if error.is_locked() {
        return error;
    }
    StoreError::OldCopy {
        path: copy.to_path_buf(),
        source: io::Error::other(text),
    }
}

fn clean_copy(copy: &Path, kinds: Kinds) -> rusqlite::Result<bool> {
    let conn = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(BUSY_LIMIT)?;
    conn.execute_batch("PRAGMA secure_delete = ON")?;
    conn.execute(DELETE, kinds)?;
    empty_wal(&conn)
}
