//! The way back to an older version after an update.
//!
//! Nothing here changes a database. The user gets the command and decides: what was
//! saved since the update isn't in the copy.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use rusqlite::{Connection, OpenFlags};

use super::look::{Look, NEWEST, look};
use super::wipe::OldGitHub;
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

/// What a user can do whose database is newer than this program.
#[derive(Debug)]
pub struct WayBack {
    best: Best,
    /// Copies that are damaged, the last one first. Only those that are newer than the
    /// best one.
    damaged: Vec<PathBuf>,
}

#[derive(Debug)]
enum Best {
    /// No command if it can't be shown as it is.
    Copy {
        copy: PathBuf,
        made: Timestamp,
        command: Option<String>,
    },
    NoCopy,
    Unclear {
        path: PathBuf,
        reason: String,
    },
}

/// What a copy is good for.
enum Fit {
    Good,
    /// This program can't open it either.
    Newer,
    Damaged,
}

impl WayBack {
    /// Looks for the newest copy that this program can open.
    pub fn find(database: &Path) -> Self {
        Self::find_for(database, i64::try_from(NEWEST).unwrap_or(i64::MAX))
    }

    /// The same for a program with this version of the database.
    pub(super) fn find_for(database: &Path, latest: i64) -> Self {
        let mut damaged = Vec::new();
        let best = best(database, latest, &mut damaged);
        let best = best.unwrap_or_else(|(path, reason)| Best::Unclear { path, reason });
        Self { best, damaged }
    }
}

/// Fails with the path that couldn't be checked, and why. An older copy doesn't take its
/// place, since the user wouldn't know what is missing in that.
fn best(
    database: &Path,
    latest: i64,
    damaged: &mut Vec<PathBuf>,
) -> Result<Best, (PathBuf, String)> {
    for (made, copy) in copies(database)? {
        match fit(&copy, latest) {
            Ok(Fit::Good) => {
                let command = command(database, &copy);
                return Ok(Best::Copy {
                    copy,
                    made,
                    command,
                });
            }
            Ok(Fit::Newer) => {}
            Ok(Fit::Damaged) => damaged.push(copy),
            Err(reason) => return Err((copy, reason)),
        }
    }
    Ok(Best::NoCopy)
}

impl fmt::Display for WayBack {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match &self.best {
            Best::Copy { copy, made, .. } => write!(
                f,
                "Or go back to the copy of {}, from before an update: {}",
                made.strftime("%Y-%m-%d %H:%M UTC"),
                copy.display()
            ),
            Best::NoCopy => {
                f.write_str("There is no copy from before an update that this version can open.")
            }
            Best::Unclear { path, reason } => write!(
                f,
                "There may be a copy from before an update, but {} could not be checked: \
                 {reason}. How to go back to one: {DOCS}",
                path.display()
            ),
        }?;
        if let Some(last) = self.damaged.first() {
            let which = match &self.best {
                Best::Copy { .. } => "A later copy",
                Best::NoCopy | Best::Unclear { .. } => "A copy",
            };
            write!(f, "\n{which} is damaged: {}", last.display())?;
            match self.damaged.len() - 1 {
                0 => {}
                more => write!(f, " (and {more} more)")?,
            }
        }
        let Best::Copy { command, .. } = &self.best else {
            return Ok(());
        };
        f.write_str("\nWhat was saved after that date isn't in it. ")?;
        match command {
            Some(command) => write!(
                f,
                "The newer database stays beside it until you delete it. \
                 This does it, then start cruisectl again:\n{command}"
            ),
            None => write!(f, "How to do it: {DOCS}"),
        }
    }
}

/// The copies that updates left with their dates, the last one first. The number in the
/// name doesn't tell which: whoever went back once can have a later copy with a lower one.
fn copies(database: &Path) -> Result<Vec<(Timestamp, PathBuf)>, (PathBuf, String)> {
    let names = names_of_copies(database).map_err(|error| {
        let folder = database.parent().unwrap_or(database);
        (folder.to_path_buf(), error.to_string())
    })?;
    let mut copies = Vec::new();
    for copy in names {
        match date(&copy) {
            Ok(Some(made)) => copies.push((made, copy)),
            Ok(None) => {}
            Err(reason) => return Err((copy, reason)),
        }
    }
    copies.sort();
    copies.reverse();
    Ok(copies)
}

/// `None` if there is no such file.
fn date(copy: &Path) -> Result<Option<Timestamp>, String> {
    if is_missing(copy) {
        return Ok(None);
    }
    let about = copy.metadata().map_err(|error| error.to_string())?;
    if !about.is_file() {
        return Ok(None);
    }
    let made = about.modified().map_err(|error| error.to_string())?;
    let made = Timestamp::try_from(made).map_err(|error| error.to_string())?;
    Ok(Some(made))
}

pub(super) fn name_of_copy(database: &Path, version: impl fmt::Display) -> PathBuf {
    suffixed(database, &format!(".before-v{version}"))
}

/// Each copy of which something is there, even if it's only a half one or a file beside
/// it. Not just those up to the version of the database: whoever went back can have
/// copies that newer versions made.
pub(super) fn names_of_copies(database: &Path) -> io::Result<BTreeSet<PathBuf>> {
    let (Some(folder), Some(name)) = (database.parent(), database.file_name()) else {
        return Ok(BTreeSet::new());
    };
    let start = format!("{}.before-v", name.to_string_lossy());
    let mut copies = BTreeSet::new();
    for entry in fs::read_dir(folder)? {
        let name = entry?.file_name();
        let Some(rest) = name.to_str().and_then(|name| name.strip_prefix(&start)) else {
            continue;
        };
        let version = rest.split(['.', '-']).next().unwrap_or(rest);
        if version.parse::<u32>().is_ok() {
            copies.insert(name_of_copy(database, version));
        }
    }
    Ok(copies)
}

/// In doubt, says why.
fn fit(copy: &Path, latest: i64) -> Result<Fit, String> {
    let version = match look(copy).map_err(|error| error.to_string())? {
        Look::Version(version) => i64::from(version),
        Look::Missing | Look::Empty | Look::Other | Look::CutOff(_) => return Ok(Fit::Damaged),
    };
    if version > latest {
        return Ok(Fit::Newer);
    }
    // Only a new database without anything in it has version 0.
    let is_whole = match is_whole(copy) {
        Err(error) if is_damaged(&error) => false,
        is_whole => is_whole.map_err(|error| error.to_string())? && version > 0,
    };
    if !is_whole {
        return Ok(Fit::Damaged);
    }
    // The check has moved them into the copy, unless another program uses it.
    match suffixed(copy, "-wal").metadata() {
        Ok(beside) if beside.len() > 0 => Err("another program uses it".into()),
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(Fit::Good),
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
/// full disk can't stop it halfway. Each step needs the one before, and the first ones make
/// sure that nothing happens if the files have changed since: the same command can run
/// again from the history of a shell, or the newer version was started in between.
fn command(database: &Path, copy: &Path) -> Option<String> {
    let aside = free_name(database);
    let mut steps = vec![format!("test -e {}", quoted(copy)?)];
    for side in SIDES {
        steps.push(format!("test ! -e {}", quoted(&suffixed(&aside, side))?));
    }
    let mut moves = Vec::new();
    // A logout from GitHub didn't get to the copies, and soon one of them is the database.
    // This comes first, since the newer version deletes the note once it got to them.
    let rest = OldGitHub::Copies.note(database);
    if !is_missing(&rest) {
        moves.push(command_to_move(&rest, &OldGitHub::All.note(database))?);
    }
    for side in SIDES {
        let from = suffixed(database, side);
        if is_missing(&from) {
            // If it is there by then, it would stay beside the copy.
            steps.push(format!("test ! -e {}", quoted(&from)?));
        } else {
            moves.push(command_to_move(&from, &suffixed(&aside, side))?);
        }
    }
    steps.append(&mut moves);
    steps.push(command_to_move(copy, database)?);
    let command = steps.join(" && ");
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
