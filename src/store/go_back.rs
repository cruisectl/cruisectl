//! The way back to an older version after an update.
//!
//! Nothing here changes a database. The user gets the command and decides: what was
//! saved since the update isn't in the copy.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags};

use super::look::{Look, look};
use super::{BUSY_LIMIT, is_damaged, suffixed};
use crate::clean::clean;
use crate::files::is_missing;

const DOCS: &str = "https://github.com/cruisectl/cruisectl/blob/main/docs/reference.md#updates";
/// The files of a database. What is beside it belongs to it alone: next to another
/// one, `SQLite` would write it into that. The database itself moves last: a start without
/// it makes a new one and deletes what is left beside it.
const SIDES: [&str; 3] = ["-wal", "-shm", ""];
/// Far less than what the UI shows of the end of the log, since the end of a command
/// alone could put the copy over the newer database.
const LONGEST_COMMAND: usize = 2000;

#[derive(Debug)]
pub enum WayBack {
    /// No command if it can't be shown as it is.
    Copy {
        copy: PathBuf,
        command: Option<String>,
    },
    NoCopy,
    Unclear {
        path: PathBuf,
        reason: String,
    },
}

impl WayBack {
    /// Looks for the newest copy that a program with this version of the database can
    /// open.
    pub(super) fn find(database: &Path, latest: i64) -> Self {
        let copies = match copies(database) {
            Ok(copies) => copies,
            Err(error) => {
                return Self::Unclear {
                    path: database.parent().unwrap_or(database).to_path_buf(),
                    reason: error.to_string(),
                };
            }
        };
        for copy in copies {
            match can_open(&copy, latest) {
                Ok(true) => {
                    let command = command(database, &copy);
                    return Self::Copy { copy, command };
                }
                Ok(false) => {}
                Err(reason) => return Self::Unclear { path: copy, reason },
            }
        }
        Self::NoCopy
    }
}

impl fmt::Display for WayBack {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Copy { copy, command } => {
                write!(
                    f,
                    "Or go back to the copy from before an update: {}\n\
                     What was saved after that isn't in it. ",
                    copy.display()
                )?;
                match command {
                    Some(command) => write!(
                        f,
                        "The newer database stays beside it until you delete it. \
                         This does it, then start cruisectl again:\n{command}"
                    ),
                    None => write!(f, "How to do it: {DOCS}"),
                }
            }
            Self::NoCopy => {
                f.write_str("There is no copy from before an update that this version can open.")
            }
            Self::Unclear { path, reason } => write!(
                f,
                "There may be a copy from before an update, but {} could not be checked: {reason}. \
                 How to go back to one: {DOCS}",
                path.display()
            ),
        }
    }
}

/// The copies that updates left, the last one first. The number in the name doesn't
/// tell which: whoever went back once can have a later copy with a lower one.
fn copies(database: &Path) -> io::Result<Vec<PathBuf>> {
    let (Some(folder), Some(name)) = (database.parent(), database.file_name()) else {
        return Ok(Vec::new());
    };
    let start = format!("{}.before-v", name.to_string_lossy());
    let mut copies: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let number = name.to_str().and_then(|name| name.strip_prefix(&start));
        if number.is_none_or(|number| number.parse::<u32>().is_err()) {
            continue;
        }
        let about = entry.path().metadata()?;
        if about.is_file() {
            copies.push((about.modified()?, entry.path()));
        }
    }
    copies.sort();
    Ok(copies.into_iter().rev().map(|(_, copy)| copy).collect())
}

/// Whether the copy is whole and not newer than `latest`. In doubt, says why.
fn can_open(copy: &Path, latest: i64) -> Result<bool, String> {
    let version = match look(copy).map_err(|error| error.to_string())? {
        Look::Version(version) => i64::from(version),
        Look::Missing | Look::Empty | Look::Other | Look::CutOff(_) => return Ok(false),
    };
    if !(1..=latest).contains(&version) {
        return Ok(false);
    }
    match is_whole(copy) {
        Err(error) if is_damaged(&error) => Ok(false),
        is_whole => is_whole.map_err(|error| error.to_string()),
    }
}

/// Not read-only: only then does closing remove the files beside the copy.
fn is_whole(copy: &Path) -> rusqlite::Result<bool> {
    let conn = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    conn.busy_timeout(BUSY_LIMIT)?;
    let answer: String = conn.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    Ok(answer == "ok")
}

/// Moves the newer database aside and the copy into its place. It only renames, so a
/// full disk can't stop it halfway, and each step needs the one before.
fn command(database: &Path, copy: &Path) -> Option<String> {
    let aside = free_name(database);
    let mut moves = Vec::new();
    for side in SIDES {
        let from = suffixed(database, side);
        if !is_missing(&from) {
            moves.push(command_to_move(&from, &suffixed(&aside, side))?);
        }
    }
    moves.push(command_to_move(copy, database)?);
    let command = moves.join(" && ");
    (command.len() <= LONGEST_COMMAND).then_some(command)
}

/// A name beside the database that nothing uses yet.
fn free_name(database: &Path) -> PathBuf {
    let is_free = |name: &PathBuf| SIDES.iter().all(|side| is_missing(&suffixed(name, side)));
    let first = suffixed(database, ".newer");
    let more = (2_u64..).map(|number| suffixed(database, &format!(".newer-{number}")));
    let mut names = std::iter::once(first.clone()).chain(more);
    names.find(is_free).unwrap_or(first)
}

fn command_to_move(from: &Path, to: &Path) -> Option<String> {
    Some(format!("mv {} {}", quoted(from)?, quoted(to)?))
}

/// For a shell. `None` if the screen would show something else than the path.
fn quoted(path: &Path) -> Option<String> {
    let text = path.to_str().filter(|text| clean(text) == *text)?;
    Some(format!("'{}'", text.replace('\'', r"'\''")))
}
