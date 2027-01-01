//! What others read of the engine's log. Only the engine writes it, in `src/engine/log.rs`.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use jiff::civil::Date;

const PREFIX: &str = "engine-";
const SUFFIX: &str = ".log";
/// How much of the end of a log is worth showing.
const TAIL_BYTES: u64 = 4096;
const TAIL_LINES: usize = 10;
/// How many of the newest files [`recent`] reads, and how much of the end of each.
const RECENT_FILES: usize = 2;
const RECENT_BYTES: u64 = 1024 * 1024;

/// The name of the file of a day.
pub fn name_of(day: Date) -> String {
    format!("{PREFIX}{day}{SUFFIX}")
}

/// The log files, oldest first.
pub fn files(folder: &Path) -> io::Result<Vec<PathBuf>> {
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
pub struct Recent {
    pub text: String,
    /// Whether the file has older lines too, which nobody has read.
    pub is_cut: bool,
}

/// The ends of the newest files, the oldest first.
pub fn recent(folder: &Path) -> io::Result<Vec<Recent>> {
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
    use tempfile::TempDir;

    use super::*;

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
}
