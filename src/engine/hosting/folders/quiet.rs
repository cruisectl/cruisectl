//! Whether a program of an earlier step still runs in a work folder.
//!
//! All of them run in a sandbox that shows them the folder at its own place, and the
//! system tells for each program what it was shown. That finds them also if the engine
//! that started them is gone.

use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

const PROGRAMS: &str = "/proc";
/// The place where something is shown, in a line about it.
const PLACE: usize = 4;

/// A terminal of the user in this folder doesn't count. Those of others can't be looked
/// at, but they aren't ours.
pub(super) fn is_quiet(folder: &Path) -> io::Result<bool> {
    let place = as_written(folder);
    is_shown_to_nobody(|shown| shown == place)
}

/// The same for this folder and all that is in it.
pub(super) fn is_quiet_within(folder: &Path) -> io::Result<bool> {
    let place = as_written(folder);
    is_shown_to_nobody(|shown| is_within(shown, &place))
}

/// Whether something is mounted in this folder for the engine itself, and so for the user.
pub(super) fn has_mount(folder: &Path) -> io::Result<bool> {
    let place = as_written(folder);
    let shown = fs::read(Path::new(PROGRAMS).join("self/mountinfo"))?;
    Ok(is_shown(&shown, |shown| is_within(shown, &place)))
}

fn is_within(shown: &[u8], place: &[u8]) -> bool {
    let rest = shown.strip_prefix(place);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(b"/"))
}

/// Whether no program was shown a place like that.
fn is_shown_to_nobody(is_there: impl Fn(&[u8]) -> bool) -> io::Result<bool> {
    for entry in fs::read_dir(PROGRAMS)? {
        let name = entry?.file_name();
        let is_program = name.as_bytes().iter().all(u8::is_ascii_digit);
        if !is_program {
            continue;
        }
        let shown = fs::read(Path::new(PROGRAMS).join(&name).join("mountinfo"));
        let shown = match shown {
            Ok(shown) => shown,
            // It has ended meanwhile, or it isn't one of ours.
            Err(error) if is_other(&error) => continue,
            Err(error) => return Err(error),
        };
        if is_shown(&shown, &is_there) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether there is such a place in what a program was shown.
fn is_shown(shown: &[u8], is_there: impl Fn(&[u8]) -> bool) -> bool {
    let mut lines = shown.split(|byte| *byte == b'\n');
    lines.any(|line| {
        let mut parts = line.split(|byte| *byte == b' ');
        parts.nth(PLACE).is_some_and(&is_there)
    })
}

/// Whether a program of the user has its place in this folder, such as a terminal. It would
/// go along if the folder was moved. One can still come right after this.
pub(super) fn has_visitor(folder: &Path) -> io::Result<bool> {
    let folder = folder.canonicalize()?;
    for entry in fs::read_dir(PROGRAMS)? {
        let place = fs::read_link(entry?.path().join("cwd"));
        // Those of others can't be looked at, and most entries are no program.
        if place.is_ok_and(|place| place.starts_with(&folder)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Linux says `EINVAL` for a program that has ended, but is still in the list.
fn is_other(error: &io::Error) -> bool {
    let is_gone = error.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error());
    let kinds = [
        ErrorKind::NotFound,
        ErrorKind::PermissionDenied,
        ErrorKind::InvalidInput,
    ];
    is_gone || kinds.contains(&error.kind())
}

/// Linux writes some characters of a path as numbers.
fn as_written(path: &Path) -> Vec<u8> {
    let mut written = Vec::new();
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b' ' | b'\t' | b'\n' | b'\\' => written.extend(format!("\\{byte:03o}").bytes()),
            byte => written.push(*byte),
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_written_as_linux_does_it() {
        let written = as_written(Path::new("/a b\\c\td"));
        assert_eq!(written, b"/a\\040b\\134c\\011d");
    }

    #[test]
    fn only_a_mount_in_the_folder_itself_counts() {
        for (folder, has) in [
            ("/proc", true),
            ("/", true),
            ("/pro", false),
            ("/proc/self/fd", false),
        ] {
            assert_eq!(
                has_mount(Path::new(folder)).expect("a look"),
                has,
                "{folder}"
            );
        }
    }
}
