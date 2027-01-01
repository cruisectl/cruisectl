//! What Linux tells about processes, in `/proc`.

use std::ffi::OsStr;
use std::fs;
use std::path::Path;

use super::Process;

/// `None` for one that has ended and only waits to be asked about.
pub(super) fn read(id: i32) -> Option<Process> {
    let text = fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
    // The name before it may contain anything.
    let (_, rest) = text.rsplit_once(')')?;
    let mut words = rest.split_whitespace();
    let state = words.next()?;
    let parent = words.next()?.parse().ok()?;
    let session = words.nth(1)?.parse().ok()?;
    let start = words.nth(15)?.parse().ok()?;
    (!["Z", "X"].contains(&state)).then_some(Process {
        id,
        parent,
        session,
        start,
    })
}

pub(super) fn ids() -> Vec<i32> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let names = entries.filter_map(|entry| Some(entry.ok()?.file_name()));
    let ids = names.filter_map(|name| OsStr::to_str(&name)?.parse().ok());
    ids.collect()
}

pub(super) fn has_variable(id: i32, wanted: &[u8]) -> bool {
    let variables = fs::read(format!("/proc/{id}/environ")).unwrap_or_default();
    let mut variables = variables.split(|byte| *byte == 0);
    variables.any(|variable| variable == wanted)
}

pub(super) fn name(id: i32) -> Option<Vec<u8>> {
    fs::read(format!("/proc/{id}/comm")).ok()
}

/// See `Process::is_detached`.
pub(super) fn is_detached(id: i32, terminal: &Path) -> bool {
    let status = fs::read_to_string(format!("/proc/{id}/status"));
    let status = status.unwrap_or_default();
    let ignored = status.lines().find_map(|line| line.strip_prefix("SigIgn:"));
    let ignored = ignored.and_then(|text| u64::from_str_radix(text.trim(), 16).ok());
    // Each signal has a bit, and this one is the first.
    if ignored.is_none_or(|signals| signals & 1 == 0) {
        return false;
    }
    let Ok(files) = fs::read_dir(format!("/proc/{id}/fd")) else {
        return false;
    };
    let mut files = files.filter_map(|file| fs::read_link(file.ok()?.path()).ok());
    // The path is marked once our side of the terminal is closed.
    let mut closed = terminal.as_os_str().to_owned();
    closed.push(" (deleted)");
    !files.any(|file| file == terminal || file.as_os_str() == closed)
}
