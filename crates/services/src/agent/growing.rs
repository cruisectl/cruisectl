//! Reads a file that a program writes line by line, while it does so.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::lines::Lines;
use super::plain;

/// For one look, in bytes. No program ever writes as much between two of them.
const MOST: u64 = 16 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Growing {
    /// Stays open, so that it is still the same one if an agent moves or deletes it.
    file: Option<File>,
    lines: Lines,
}

impl Growing {
    /// What it has already doesn't count. If it can't be read, the first look searches for it.
    pub fn from_now_on(path: &Path) -> Self {
        let at_end = |mut file: File| file.seek(SeekFrom::End(0)).map(|_| file);
        Self {
            file: plain::open(path).and_then(at_end).ok(),
            lines: Lines::default(),
        }
    }

    /// The lines that are new and complete. `find` says where the file is, as long as nobody
    /// has found it.
    pub fn look(&mut self, find: impl FnOnce() -> Option<PathBuf>) -> Vec<Vec<u8>> {
        if self.file.is_none() {
            self.file = find().and_then(|path| plain::open(&path).ok());
        }
        // What was read before an error still counts.
        let mut new = Vec::new();
        if let Some(file) = &mut self.file
            && let Err(error) = read_on(file, &mut new)
        {
            tracing::warn!("could not read a conversation: {}", error.kind());
        }
        self.lines.take(&new)
    }
}

fn read_on(file: &mut File, new: &mut Vec<u8>) -> io::Result<()> {
    if file.stream_position()? > file.metadata()?.len() {
        // Somebody has cut it, and the program writes on at its new end.
        file.rewind()?;
    }
    file.take(MOST).read_to_end(new)?;
    Ok(())
}
