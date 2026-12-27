//! The engine's log: one file per day, the last seven days, without tokens.

use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use tracing::{Level, Subscriber};

use crate::cli::VERSION;
use crate::secrets::{Secret, redact};

const KEPT_FILES: usize = 7;
const PREFIX: &str = "engine-";
const SUFFIX: &str = ".log";
/// How much of the end of a log is worth showing.
const TAIL_BYTES: u64 = 4096;
const TAIL_LINES: usize = 10;

/// How the entry about a crash begins. Its place in the code follows.
pub(crate) const CRASH: &str = "something went wrong at ";
/// Where that entry is written.
pub(crate) const CRASH_FILE: &str = "src/engine/lifecycle.rs";
/// Around the version in the entries that say which build writes from there on: the first
/// one of an engine, and the first one of each new file.
pub(crate) const ENGINE: &str = "engine ";
pub(crate) const STARTED: &str = " started";
pub(crate) const GOES_ON: &str = " goes on";
/// Where these entries are written.
pub(crate) const BUILD_FILES: [&str; 2] = [CRASH_FILE, "src/engine/log.rs"];
/// How many of the newest files [`recent`] reads, and how much of the end of each.
const RECENT_FILES: usize = 2;
const RECENT_BYTES: u64 = 1024 * 1024;

/// What the log blacks out. Clones share the same list, so that a token which
/// turns up later can be added before anyone uses it.
#[derive(Clone, Debug, Default)]
pub struct Hidden(Arc<Mutex<Vec<Secret>>>);

impl Hidden {
    /// Nothing is ever taken away, since an old token may still be valid.
    pub fn add(&self, forms: Vec<Secret>) {
        let mut hidden = self.list();
        for form in forms {
            if hidden.iter().all(|known| known.expose() != form.expose()) {
                hidden.push(form);
            }
        }
    }

    pub(super) fn redact(&self, text: &str) -> String {
        redact(text, &self.list())
    }

    fn list(&self) -> MutexGuard<'_, Vec<Secret>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Sends everything the program logs from now on to files in `folder`, which
/// must exist.
pub fn start(folder: &Path, hidden: Hidden) -> io::Result<()> {
    let log = DailyLog::open(folder, hidden, today)?;
    // This only fails if the process has a log already, which then stays.
    let _ = tracing::subscriber::set_global_default(writing_to(log));
    Ok(())
}

/// Each entry names its place in the code, which is all that a report shows of it.
fn writing_to(log: DailyLog) -> impl Subscriber + Send + Sync {
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_target(false)
        .with_file(true)
        .with_line_number(true)
        .with_max_level(Level::INFO)
        .with_writer(Mutex::new(log))
        .finish()
}

/// The days of the files and the times in the lines are both in UTC.
fn today() -> Date {
    TimeZone::UTC.to_datetime(Timestamp::now()).date()
}

struct DailyLog {
    folder: PathBuf,
    hidden: Hidden,
    today: fn() -> Date,
    day: Date,
    file: File,
}

impl DailyLog {
    fn open(folder: &Path, hidden: Hidden, today: fn() -> Date) -> io::Result<Self> {
        let day = today();
        let file = open_day(folder, day)?;
        Ok(Self {
            folder: folder.to_path_buf(),
            hidden,
            today,
            day,
            file,
        })
    }
}

impl Write for DailyLog {
    /// Gets whole entries, so that no token is split between two calls.
    fn write(&mut self, entry: &[u8]) -> io::Result<usize> {
        let day = (self.today)();
        // If the new file cannot be opened, the old one goes on, and the next
        // entry tries again.
        if day != self.day
            && let Ok(mut file) = open_day(&self.folder, day)
        {
            // Without it, only a report about a problem says less.
            let _ = file.write_all(build_that_goes_on().as_bytes());
            self.file = file;
            self.day = day;
        }
        let clean = self.hidden.redact(&String::from_utf8_lossy(entry));
        self.file.write_all(in_one(&clean).as_bytes())?;
        Ok(entry.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Looks like any other entry, which can't be written from in here.
fn build_that_goes_on() -> String {
    let (now, file, line) = (Timestamp::now(), file!(), line!());
    format!("{now}  INFO {file}:{line}: {ENGINE}{VERSION}{GOES_ON}\n")
}

/// Indents all lines of an entry but the first, so that no text from outside can look
/// like an entry of its own.
fn in_one(entry: &str) -> String {
    let (text, end) = match entry.strip_suffix('\n') {
        Some(text) => (text, "\n"),
        None => (entry, ""),
    };
    text.replace('\n', "\n    ") + end
}

/// Opens the file of this day and removes the oldest ones.
fn open_day(folder: &Path, day: Date) -> io::Result<File> {
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(folder.join(format!("{PREFIX}{day}{SUFFIX}")))?;
    file.set_permissions(Permissions::from_mode(0o600))?;
    // Too many logs are better than none.
    if let Err(error) = delete_old(folder) {
        writeln!(file, "could not delete old logs: {}", error.kind())?;
    }
    Ok(file)
}

/// Tries all of them, and returns the last error.
fn delete_old(folder: &Path) -> io::Result<()> {
    let mut result = Ok(());
    for old in files(folder)?.iter().rev().skip(KEPT_FILES) {
        if let Err(error) = fs::remove_file(old) {
            result = Err(error);
        }
    }
    result
}

/// The log files, oldest first.
fn files(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let day = name
            .to_str()
            .and_then(|name| name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX));
        if day.is_some_and(|day| day.parse::<Date>().is_ok()) {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

/// The newest lines of a file of the log, oldest first.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Recent {
    pub text: String,
    /// Whether the file has older lines too, which nobody has read.
    pub is_cut: bool,
}

/// The ends of the newest files, the oldest first.
pub(crate) fn recent(folder: &Path) -> io::Result<Vec<Recent>> {
    let files = files(folder)?;
    let newest = &files[files.len().saturating_sub(RECENT_FILES)..];
    newest
        .iter()
        .map(|file| end_of(file, RECENT_BYTES))
        .collect()
}

/// At most so many bytes from the end of the file, without half a line at the start.
fn end_of(file: &Path, most: u64) -> io::Result<Recent> {
    let mut file = File::open(file)?;
    let length = file.metadata()?.len();
    let is_cut = length > most;
    // One byte more shows whether a line begins there.
    file.seek(SeekFrom::Start(length.saturating_sub(most + 1)))?;
    let mut bytes = Vec::new();
    file.take(most + 1).read_to_end(&mut bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if is_cut {
        text = text.split_once('\n').map_or("", |(_, rest)| rest).into();
    }
    Ok(Recent { text, is_cut })
}

/// The end of the log at one moment, to tell later what is new.
pub struct Mark {
    newest: Option<PathBuf>,
    length: u64,
}

impl Mark {
    pub fn now(folder: &Path) -> Self {
        let newest = files(folder).ok().and_then(|files| files.last().cloned());
        let length = newest.as_ref().and_then(|file| file.metadata().ok());
        Self {
            newest,
            length: length.map_or(0, |metadata| metadata.len()),
        }
    }

    /// The last lines that were written since, or nothing if there are none.
    pub fn new_lines(&self, folder: &Path) -> io::Result<String> {
        let Some(newest) = files(folder)?.pop() else {
            return Ok(String::new());
        };
        let known = if self.newest.as_ref() == Some(&newest) {
            self.length
        } else {
            0
        };
        let mut file = File::open(newest)?;
        let end = file.metadata()?.len();
        file.seek(SeekFrom::Start(known.max(end.saturating_sub(TAIL_BYTES))))?;
        let mut bytes = Vec::new();
        file.take(TAIL_BYTES).read_to_end(&mut bytes)?;
        let text = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = text.lines().collect();
        Ok(lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use jiff::civil::date;
    use tempfile::TempDir;

    use super::*;

    thread_local! {
        static DAY: Cell<i8> = const { Cell::new(1) };
    }

    fn test_day() -> Date {
        date(2026, 12, DAY.get())
    }

    fn open(folder: &TempDir) -> DailyLog {
        DailyLog::open(folder.path(), Hidden::default(), test_day).expect("should open")
    }

    fn names(folder: &TempDir) -> Vec<String> {
        let files = files(folder.path()).expect("should list");
        let name = |file: &PathBuf| Some(file.file_name()?.to_str()?.to_string());
        files.iter().filter_map(name).collect()
    }

    #[test]
    fn every_day_gets_a_private_file_and_seven_are_kept() {
        let folder = TempDir::new().expect("temp dir");
        let other = folder.path().join("engine-notes.log");
        fs::write(&other, "mine").expect("write");
        let mut log = open(&folder);

        for day in 1..=9 {
            DAY.set(day);
            writeln!(log, "day {day}").expect("should write");
        }

        let names = names(&folder);
        assert_eq!(names.len(), 7, "{names:?}");
        assert_eq!(names[0], "engine-2026-12-03.log");
        let last = folder.path().join(&names[6]);
        let text = fs::read_to_string(&last).expect("read");
        assert!(text.ends_with("\nday 9\n"), "{text}");
        let mode = last.metadata().expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(other.exists(), "other files stay");
    }

    #[test]
    fn a_log_that_cannot_be_deleted_stops_nothing() {
        let folder = TempDir::new().expect("temp dir");
        // Folders cannot be deleted like files.
        for day in 1..=3 {
            let name = format!("engine-2026-11-0{day}.log");
            fs::create_dir(folder.path().join(name)).expect("create");
        }
        let mut log = open(&folder);

        for day in 1..=9 {
            DAY.set(day);
            writeln!(log, "day {day}").expect("should write");
        }

        let names = names(&folder);
        assert_eq!(names.len(), 3 + 7, "the others are deleted: {names:?}");
        let text = fs::read_to_string(folder.path().join(&names[9])).expect("read");
        assert!(text.starts_with("could not delete old logs: "), "{text}");
        assert!(text.ends_with("day 9\n"), "{text}");
    }

    #[test]
    fn the_old_file_goes_on_until_the_new_one_can_be_opened() {
        let folder = TempDir::new().expect("temp dir");
        let first = folder.path().join("engine-2026-12-01.log");
        let second = folder.path().join("engine-2026-12-02.log");
        let mut log = open(&folder);
        fs::create_dir(&second).expect("create");
        DAY.set(2);

        writeln!(log, "blocked").expect("should write");
        fs::remove_dir(&second).expect("remove");
        writeln!(log, "free").expect("should write");

        assert_eq!(fs::read_to_string(first).expect("read"), "blocked\n");
        let text = fs::read_to_string(second).expect("read");
        assert!(text.ends_with("\nfree\n"), "{text}");
        assert!(!text.contains("blocked"), "{text}");
    }

    /// The start of an engine can be many files ago.
    #[test]
    fn a_new_day_begins_with_the_build_that_writes() {
        let folder = TempDir::new().expect("temp dir");
        let mut log = open(&folder);
        writeln!(log, "one").expect("should write");
        DAY.set(2);
        writeln!(log, "two").expect("should write");
        writeln!(log, "three").expect("should write");

        let read = |day| {
            let file = folder.path().join(format!("engine-2026-12-0{day}.log"));
            fs::read_to_string(file).expect("read")
        };
        assert_eq!(read(1), "one\n", "the start says it itself");
        let text = read(2);
        let (first, rest) = text.split_once('\n').expect("a line");
        let (time, entry) = first.split_once("  INFO ").expect("its level");
        time.parse::<Timestamp>().expect("a time");
        let entry = entry.strip_prefix("src/engine/log.rs:").expect("its place");
        let (line, message) = entry.split_once(": ").expect("a message");
        line.parse::<u32>().expect("a number");
        assert_eq!(message, format!("engine {VERSION} goes on"));
        assert_eq!(rest, "two\nthree\n");
    }

    #[test]
    fn a_restart_adds_to_the_file_and_makes_it_private() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("engine-2026-12-01.log");
        fs::write(&file, "before\n").expect("write");
        fs::set_permissions(&file, Permissions::from_mode(0o644)).expect("chmod");

        writeln!(open(&folder), "after").expect("should write");

        assert_eq!(fs::read_to_string(&file).expect("read"), "before\nafter\n");
        let mode = file.metadata().expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn tokens_are_blacked_out() {
        let folder = TempDir::new().expect("temp dir");
        let hidden = Hidden::default();
        hidden.add(vec![Secret::new("abc123")]);
        let mut log = DailyLog::open(folder.path(), hidden.clone(), test_day).expect("should open");

        log.write_all(b"login with abc123 failed\n").expect("write");
        // As after a new login while the engine runs.
        hidden.add(vec![Secret::new("new-one"), Secret::new("abc123")]);
        log.write_all(b"abc123, new-one\n").expect("write");

        let file = folder.path().join("engine-2026-12-01.log");
        let text = fs::read_to_string(file).expect("read");
        assert_eq!(text, "login with *** failed\n***, ***\n");
        assert_eq!(hidden.list().len(), 2);
    }

    fn read_recent(folder: &TempDir) -> String {
        let files = recent(folder.path()).expect("read");
        assert!(files.iter().all(|file| !file.is_cut));
        files.into_iter().map(|file| file.text).collect()
    }

    #[test]
    fn an_entry_says_where_it_comes_from() {
        let folder = TempDir::new().expect("temp dir");
        tracing::subscriber::with_default(writing_to(open(&folder)), || {
            tracing::warn!("a text");
        });

        let text = read_recent(&folder);
        let (_, entry) = text.split_once(" WARN ").expect("its level");
        let line = entry.strip_prefix("src/engine/log.rs:").expect("its place");
        let (line, message) = line.split_once(": ").expect("a message");
        line.parse::<u32>().expect("a number");
        assert_eq!(message, "a text\n");
    }

    #[test]
    fn a_text_with_line_breaks_stays_one_entry() {
        let folder = TempDir::new().expect("temp dir");
        let mut log = open(&folder);

        log.write_all(b"one\n2026-12-01 ERROR two\nthree\n")
            .expect("write");
        log.write_all(b"next\n").expect("write");

        let text = read_recent(&folder);
        assert_eq!(text, "one\n    2026-12-01 ERROR two\n    three\nnext\n");
    }

    #[test]
    fn only_the_two_newest_files_are_recent() {
        let folder = TempDir::new().expect("temp dir");
        let mut log = open(&folder);
        for day in 1..=3 {
            DAY.set(day);
            writeln!(log, "day {day}").expect("write");
        }

        let text = read_recent(&folder);
        let is_mine = |line: &&str| line.starts_with("day");
        let days: Vec<_> = text.lines().filter(is_mine).collect();
        assert_eq!(days, ["day 2", "day 3"]);
    }

    #[test]
    fn the_end_of_a_long_file_begins_with_a_whole_line() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a");
        fs::write(&file, "one\ntwo\nthree\n").expect("write");
        let end = |most| end_of(&file, most).expect("read").text;

        assert_eq!(end(6), "three\n");
        assert_eq!(end(7), "three\n");
        assert_eq!(end(10), "two\nthree\n");
        assert_eq!(end(13), "two\nthree\n");
        assert_eq!(end(14), "one\ntwo\nthree\n");
        assert_eq!(end(2), "");
    }

    #[test]
    fn a_mark_shows_only_what_is_new() {
        let folder = TempDir::new().expect("temp dir");
        let nothing = Mark::now(folder.path());
        assert_eq!(nothing.new_lines(folder.path()).expect("read"), "");
        let mut log = open(&folder);
        writeln!(log, "old").expect("write");
        let mark = Mark::now(folder.path());

        for number in 1..=12 {
            writeln!(log, "line {number}").expect("write");
        }

        let new = mark.new_lines(folder.path()).expect("read");
        assert!(new.starts_with("line 3\n"), "{new}");
        assert!(new.ends_with("line 12"), "{new}");
        DAY.set(2);
        writeln!(log, "tomorrow").expect("write");
        for mark in [mark, nothing] {
            let new = mark.new_lines(folder.path()).expect("read");
            assert!(new.ends_with(" goes on\ntomorrow"), "{new}");
        }
    }
}
