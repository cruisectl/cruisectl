//! Saves and loads the last known data and the action log.
//!
//! The store holds no rules about stories or pull requests. Secrets must be
//! removed from texts before they get here.

mod cache;
mod commented_prs;
mod deeds;
mod drafts;
mod go_back;
mod last_looks;
mod links;
mod log;
pub mod look;
mod main_runs;
mod noticed;
mod numbers;
mod promised_stories;
mod remarks;
mod repo_rules;
mod rules;
mod said;
mod sessions;
mod setup_answers;
mod wipe;
mod works;

#[cfg(test)]
mod go_back_tests;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod left_over;
#[cfg(test)]
mod sample_tests;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod session_samples;
#[cfg(test)]
mod stage_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod upgrade_tests;
#[cfg(test)]
mod wipe_tests;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod work_samples;

use std::fs::{self, OpenOptions, Permissions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, backup::Progress};
use rusqlite_migration::{M, Migrations};
use thiserror::Error;

use crate::files::remove_if_there;

pub use cache::{Cached, Loaded, Meta};
pub use commented_prs::CommentedPrs;
pub use deeds::{DeedState, SavedDeed};
pub use drafts::DraftChange;
pub use go_back::WayBack;
pub use links::PrLink;
pub use main_runs::SavedMainRun;

pub use promised_stories::PromisedStory;
pub use remarks::RemarkAnswer;
pub use repo_rules::{SavedRules, UnreadRules};
pub use rules::CommentsOfPr;
pub use said::{Said, SavedSaid};
pub use sessions::{OpenPush, Program, SavedSession};
pub use setup_answers::SavedSetupAnswer;
pub use wipe::{Copies, OldGitHub, is_github_marked, is_marked, mark, mark_github};
#[cfg(any(test, feature = "testing"))]
pub use work_samples::{saved_works, work_records};
pub use works::{
    Beside, LostWork, Note, NoteKind, SavedReady, SavedWork, SentDeed, StepLine, StepPart,
    StepResult, StoryCheck, ToldStory, TrialSecrets,
};

/// One entry per database version, oldest first. Never change a released one.
/// When a cached type changes, add one with `DELETE FROM cache WHERE kind <>
/// 'account'`: without the account, the next start takes the data for that of
/// someone else. Nothing may ever remove entries of the action log.
const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE cache (
        kind TEXT NOT NULL,
        id TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (kind, id)
    );
    CREATE TABLE action_log (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        entry TEXT NOT NULL
    );
    CREATE TRIGGER action_log_no_update BEFORE UPDATE ON action_log
    BEGIN SELECT RAISE(ABORT, 'the action log is append-only'); END;
    CREATE TRIGGER action_log_no_delete BEFORE DELETE ON action_log
    BEGIN SELECT RAISE(ABORT, 'the action log is append-only'); END;
    -- INSERT OR REPLACE removes the old row without firing the delete trigger.
    CREATE TRIGGER action_log_no_replace BEFORE INSERT ON action_log
    WHEN EXISTS (SELECT 1 FROM action_log WHERE seq = NEW.seq)
    BEGIN SELECT RAISE(ABORT, 'the action log is append-only'); END;
",
    // Stories and columns got the statuses of Jira.
    "DELETE FROM cache",
    // An action got two entries in the log. Nothing changes in the database, but
    // older versions would show both, so they have to refuse it.
    "SELECT 1",
    // The board got the account that it belongs to, and the log the site.
    "DELETE FROM cache",
    // Agents got more states. Sessions of our own are no copy of anything, so
    // they are not in the cache.
    "
    DELETE FROM cache WHERE kind = 'session';
    CREATE TABLE session (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        json TEXT NOT NULL
    );
",
    // Pull requests and runs got the shape that GitHub gives them. The new tables
    // are the user's own: nothing can bring their rows back, so no migration may
    // ever empty them.
    "
    DELETE FROM cache WHERE kind <> 'account';
    CREATE TABLE pr_links (
        repo TEXT NOT NULL,
        number INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    );
    CREATE TABLE remark_answers (
        repo TEXT NOT NULL,
        number INTEGER NOT NULL,
        remark TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, number, remark)
    );
    CREATE TABLE review_drafts (
        repo TEXT NOT NULL,
        number INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    );
",
    // Repos got the environments that need no typed name. What was sent to GitHub
    // is the user's own too, or else it could be sent twice.
    "
    DELETE FROM cache WHERE kind <> 'account';
    CREATE TABLE deeds (
        id TEXT PRIMARY KEY,
        json TEXT NOT NULL
    );
",
    // Columns got limits, and a board without sprints says where its backlog is.
    "DELETE FROM cache WHERE kind <> 'account'",
    // Runs got what tells which of them can replace each other.
    "DELETE FROM cache WHERE kind = 'run'",
    // The works of the automatic loop. They are the user's own too. A work can be
    // found by its place even if the rest of it can't be read. Its steps say what
    // may have been done already, so they are only added to.
    "
    CREATE TABLE works (
        id TEXT PRIMARY KEY,
        story TEXT NOT NULL,
        repo TEXT NOT NULL,
        branch TEXT NOT NULL,
        work TEXT NOT NULL,
        beside TEXT NOT NULL
    );
    CREATE TABLE work_steps (
        seq INTEGER PRIMARY KEY AUTOINCREMENT,
        work TEXT NOT NULL,
        step TEXT NOT NULL,
        part TEXT NOT NULL,
        json TEXT NOT NULL,
        UNIQUE (step, part)
    );
    CREATE INDEX work_steps_of ON work_steps (work, seq);
    CREATE TRIGGER work_steps_no_update BEFORE UPDATE ON work_steps
    BEGIN SELECT RAISE(ABORT, 'the steps of a work are only added to'); END;
    CREATE TRIGGER work_steps_no_delete BEFORE DELETE ON work_steps
    BEGIN SELECT RAISE(ABORT, 'the steps of a work are only added to'); END;
    CREATE TRIGGER work_steps_no_replace BEFORE INSERT ON work_steps
    WHEN EXISTS (SELECT 1 FROM work_steps WHERE seq = NEW.seq)
    BEGIN SELECT RAISE(ABORT, 'the steps of a work are only added to'); END;
    -- What was saved first stays, also if the same is saved again.
    CREATE TRIGGER work_steps_once BEFORE INSERT ON work_steps
    WHEN EXISTS (SELECT 1 FROM work_steps WHERE step = NEW.step AND part = NEW.part)
    BEGIN SELECT RAISE(IGNORE); END;
    CREATE TABLE findings (
        work TEXT NOT NULL,
        id TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (work, id)
    );
    CREATE TABLE proofs (
        work TEXT NOT NULL,
        id TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (work, id)
    );
    CREATE TABLE accepted (
        work TEXT NOT NULL,
        id TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (work, id)
    );
    CREATE TABLE ready (
        site TEXT NOT NULL,
        story TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (site, story)
    );
    CREATE TABLE queue (
        place INTEGER PRIMARY KEY,
        work TEXT NOT NULL UNIQUE
    );
",
    // Which commits the user has seen is their own too.
    "
    CREATE TABLE last_looks (
        repo TEXT NOT NULL,
        number INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    );
",
    // What an AI said to a reviewer. It costs usage to get it again.
    "
    CREATE TABLE review_hints (
        repo TEXT NOT NULL,
        number INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    );
",
    // How the works went is kept for good, also once a work is forgotten.
    "
    CREATE TABLE work_records (
        work TEXT PRIMARY KEY,
        json TEXT NOT NULL
    );
",
    // What agents noticed is kept until the user puts it away, also once the work is
    // forgotten.
    "
    CREATE TABLE noticed (
        step TEXT NOT NULL,
        nth INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (step, nth)
    );
    CREATE TABLE noticed_gaps (
        step TEXT PRIMARY KEY,
        json TEXT NOT NULL
    );
",
    // What an AI prepared for the comments of colleagues. It costs usage to get it again.
    "
    CREATE TABLE prepared_replies (
        repo TEXT NOT NULL,
        number INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    );
",
    // Comments of reviews, from which rules for a repo can come. The times are numbers, so
    // that old ones can be found.
    "
    CREATE TABLE review_comments (
        repo TEXT NOT NULL,
        number INTEGER NOT NULL,
        kind TEXT NOT NULL,
        id TEXT NOT NULL,
        whose TEXT NOT NULL,
        at INTEGER NOT NULL,
        kept INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, number, kind, id)
    );
",
    // How an AI would split a pull request. The same goes for it.
    "
    CREATE TABLE proposed_splits (
        repo TEXT NOT NULL,
        number INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    );
",
    // Notes on lines of a work folder that has no pull request yet. They are the user's own.
    "
    CREATE TABLE folder_notes (
        repo TEXT NOT NULL,
        branch TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, branch)
    );
",
    // What an AI suggested as rules for a repo, and what the user didn't want. It costs usage
    // to get it again. What the pull requests of the comments say about their stories. And the
    // stories whose code goes to no AI service, once the works on them are gone.
    "
    CREATE TABLE repo_rules (
        whose TEXT NOT NULL,
        repo TEXT NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (whose, repo)
    );
    CREATE TABLE commented_prs (
        repo TEXT NOT NULL,
        number INTEGER NOT NULL,
        whose TEXT NOT NULL,
        read INTEGER NOT NULL,
        json TEXT NOT NULL,
        PRIMARY KEY (repo, number)
    );
    CREATE TABLE promised_stories (
        story TEXT NOT NULL,
        site TEXT NOT NULL,
        kept INTEGER NOT NULL,
        PRIMARY KEY (story, site)
    );
",
];

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("This database was made by a newer cruisectl. Please update.")]
    Newer,
    #[error("Could not set up {}: {source}. Check the folder and its permissions.", path.display())]
    File { path: PathBuf, source: io::Error },
    #[error(
        "{} is damaged or is not a cruisectl database. Move it away and start cruisectl again.",
        path.display()
    )]
    Damaged { path: PathBuf },
    #[error(
        "Could not open the database {}: {source}. Close other cruisectl processes, \
         then check the disk space and the file's permissions.",
        path.display()
    )]
    Open {
        path: PathBuf,
        source: rusqlite::Error,
    },
    #[error(
        "Could not update the database {}: {source}. Your data is as before, and the version \
         of cruisectl from before the update still opens it. Please report this.",
        path.display()
    )]
    Migration {
        path: PathBuf,
        source: rusqlite_migration::Error,
    },
    #[error("The database failed: {0}. Restart cruisectl and check the disk space.")]
    Database(#[from] rusqlite::Error),
    #[error("Two items of kind {kind} have the ID {id}, so nothing was saved. Please report this.")]
    Duplicate { kind: &'static str, id: String },
    #[error("Could not save data: {0}. Please report this.")]
    Encode(#[from] serde_json::Error),
    #[error(
        "Could not clean {}, an old copy of your data: {source}. If you don't need it, delete it.",
        path.display()
    )]
    OldCopy { path: PathBuf, source: io::Error },
    #[error(
        "Could not clean {}, an old copy of your data, because another program uses it. Close \
         that program.",
        path.display()
    )]
    CopyInUse { path: PathBuf },
    #[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "))]
    OldCopies(Vec<StoreError>),
    #[error("The saved board settings are damaged. Sync to load them again.")]
    DamagedMeta,
    #[error("The last run of these tests can't be read any more.")]
    DamagedMainRun,
    #[error("Something went wrong while saving. Restart cruisectl.")]
    Interrupted,
}

/// How long a single call waits while another program has locked the database.
const BUSY_LIMIT: Duration = Duration::from_millis(250);

impl StoreError {
    /// Whether another program has locked the database, so that it may work soon.
    pub fn is_locked(&self) -> bool {
        let code = match self {
            Self::Database(error) => error.sqlite_error_code(),
            _ => None,
        };
        matches!(
            code,
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
        )
    }

    /// Names the file in an SQLite error that happened while opening it.
    fn while_opening(self, path: &Path) -> Self {
        let path = path.to_path_buf();
        match self {
            Self::Database(source) if is_damaged(&source) => Self::Damaged { path },
            Self::Database(source) => Self::Open { path, source },
            other => other,
        }
    }
}

fn is_damaged(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
    )
}

/// The database of one profile.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
    path: PathBuf,
    /// Set while the files may still hold a board that was deleted.
    rest: Option<Copies>,
    /// The same for what GitHub told before a logout or to somebody else.
    old_github: Option<OldGitHub>,
}

impl Store {
    /// Opens or creates the database. Its folder must exist.
    ///
    /// The caller must hold the profile lock: two processes that upgrade at
    /// the same time would write the same copy of the old database.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::open_with(path, MIGRATIONS)
    }

    fn open_with(path: &Path, migrations: &[&str]) -> Result<Self, StoreError> {
        Self::connect(path, migrations).map_err(|error| error.while_opening(path))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn connect(path: &Path, migrations: &[&str]) -> Result<Self, StoreError> {
        make_private(path)?;
        let version = stored_version(path)?;
        let latest = i64::try_from(migrations.len()).unwrap_or(i64::MAX);
        if version > latest {
            return Err(StoreError::Newer);
        }
        let mut conn = Connection::open(path)?;
        // Version 0 is a new file: there is nothing to keep yet.
        if version > 0 && version < latest {
            let copy = go_back::name_of_copy(path, latest);
            back_up(&conn, &copy, version)?;
        }
        // Deleted rows are overwritten, not just left out.
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA secure_delete = ON")?;
        let steps: Vec<M> = migrations.iter().map(|sql| M::up(sql)).collect();
        Migrations::from_slice(&steps)
            .to_latest(&mut conn)
            .map_err(|source| StoreError::Migration {
                path: path.to_path_buf(),
                source,
            })?;
        conn.busy_timeout(BUSY_LIMIT)?;
        let store = Self {
            conn,
            path: path.to_path_buf(),
            rest: None,
            old_github: OldGitHub::of(path),
        };
        // An engine that was killed may have left deleted rows there.
        store.empty_wal()?;
        Ok(store)
    }
}

/// Reads the version without writing, so that a newer database stays as it is.
fn stored_version(path: &Path) -> Result<i64, StoreError> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    Ok(user_version(&conn)?)
}

fn user_version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
}

/// Copies the database, including what is still in its WAL file. A copy that
/// is not of `version` is discarded, and an older copy stays.
fn back_up(conn: &Connection, target: &Path, version: i64) -> Result<(), StoreError> {
    // Copy under another name first: neither a half copy nor upgraded data
    // must replace a good one.
    let partial = suffixed(target, ".partial");
    remove_if_there(&partial).map_err(|source| file_error(&partial, source))?;
    let copied = copy_if_current(conn, &partial, target, version);
    if copied.is_err() {
        // Best effort: the error of the copy is the one the user needs.
        for side in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(suffixed(&partial, side));
        }
    }
    copied
}

/// Writes the copy to `partial`, then moves it to `target` or discards it.
fn copy_if_current(
    conn: &Connection,
    partial: &Path,
    target: &Path,
    version: i64,
) -> Result<(), StoreError> {
    make_private(partial)?;
    conn.backup("main", partial, None::<fn(Progress)>)?;
    // Not read-only: only then does closing remove the WAL files of the copy.
    let copied = user_version(&Connection::open(partial)?)?;
    if copied == version {
        fs::rename(partial, target).map_err(|source| file_error(target, source))
    } else {
        fs::remove_file(partial).map_err(|source| file_error(partial, source))
    }
}

/// Creates the file if it is missing and lets only the owner read it.
/// SQLite gives new WAL files the same mode as the database.
fn make_private(path: &Path) -> Result<(), StoreError> {
    let owner_only = Permissions::from_mode(0o600);
    OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)
        .and_then(|file| file.set_permissions(owner_only.clone()))
        .map_err(|source| file_error(path, source))?;
    for side in ["-wal", "-shm"] {
        let side = suffixed(path, side);
        match fs::set_permissions(&side, owner_only.clone()) {
            Err(source) if source.kind() != ErrorKind::NotFound => {
                return Err(file_error(&side, source));
            }
            _ => {}
        }
    }
    Ok(())
}

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn file_error(path: &Path, source: io::Error) -> StoreError {
    StoreError::File {
        path: path.to_path_buf(),
        source,
    }
}
