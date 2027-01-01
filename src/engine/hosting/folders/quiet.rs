//! Whether a program of an earlier step still runs in a work folder.
//!
//! All of them run in a sandbox that shows them the folder at its own place, and the
//! system tells for each program what it was shown. That finds them also if the engine
//! that started them is gone. macOS shows all programs the same places, so there, each start
//! of an agent leaves a note beside the temporary folders.

use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;

#[cfg(target_os = "macos")]
use crate::family::programs_in;
use crate::pty::may_run;

const PROGRAMS: &str = "/proc";
/// The place where something is shown, in a line about it.
const PLACE: usize = 4;

/// A terminal of the user in this folder doesn't count. Those of others can't be looked
/// at, but they aren't ours. `temps` is where the temporary folders of all steps are.
pub(super) fn is_quiet(folder: &Path, temps: &Path) -> io::Result<bool> {
    let place = as_written(folder);
    let is_shown = !is_shown_to_nobody(|shown| shown == place)?;
    Ok(!is_shown && !may_run(temps, |used| used == real(folder))?)
}

/// The same for this folder and all that is in it.
pub(super) fn is_quiet_within(folder: &Path, temps: &Path) -> io::Result<bool> {
    let place = as_written(folder);
    let is_shown = !is_shown_to_nobody(|shown| is_within(shown, &place))?;
    Ok(!is_shown && !may_run(temps, |used| used.starts_with(real(folder)))?)
}

/// Why nothing can be done in a work folder that isn't quiet.
pub(super) fn still_runs(folder: impl std::fmt::Display) -> String {
    with_way_out(format!(
        "A program from earlier still runs in the work folder {folder}"
    ))
}

/// Adds what helps for sure if one of our programs doesn't end.
pub(super) fn with_way_out(why: impl Into<String>) -> String {
    let mut why = why.into();
    // Nobody could find it there.
    if cfg!(target_os = "macos") {
        why.push_str(". If this doesn't change, restart your Mac");
    }
    why
}

/// Notes have real paths. A folder that is gone has none, and then its name has to do.
fn real(folder: &Path) -> PathBuf {
    folder.canonicalize().unwrap_or_else(|_| folder.into())
}

/// Whether something is mounted in this folder for the engine itself, and so for the user.
#[cfg(target_os = "linux")]
pub(super) fn has_mount(folder: &Path) -> io::Result<bool> {
    let place = as_written(folder);
    let shown = fs::read(Path::new(PROGRAMS).join("self/mountinfo"))?;
    Ok(is_shown(&shown, |shown| is_within(shown, &place)))
}

/// macOS writes `DISK on PLACE (KIND, …)` for each. A name that only looks like that keeps the
/// folder, which does no harm.
#[cfg(target_os = "macos")]
pub(super) fn has_mount(folder: &Path) -> io::Result<bool> {
    let folder = folder.canonicalize()?;
    let mounts = Command::new("/sbin/mount").env_clear().output()?;
    if !mounts.status.success() {
        return Err(io::Error::other("the disks can't be listed"));
    }
    let place = [b" on ", folder.as_os_str().as_bytes()].concat();
    let is_there = |end: &[u8]| {
        let wanted = [&place, end].concat();
        let mut parts = mounts.stdout.windows(wanted.len());
        parts.any(|part| part == wanted)
    };
    Ok(is_there(b" (") || is_there(b"/"))
}

fn is_within(shown: &[u8], place: &[u8]) -> bool {
    let rest = shown.strip_prefix(place);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(b"/"))
}

/// Whether no program was shown a place like that.
fn is_shown_to_nobody(is_there: impl Fn(&[u8]) -> bool) -> io::Result<bool> {
    if cfg!(target_os = "macos") {
        return Ok(true);
    }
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
#[cfg(target_os = "linux")]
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

/// The same as on Linux.
#[cfg(target_os = "macos")]
pub(super) fn has_visitor(folder: &Path) -> io::Result<bool> {
    let programs = programs_in(&folder.canonicalize()?)?;
    Ok(!programs.is_empty())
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
    fn a_folder_with_a_note_about_an_agent_is_not_quiet() {
        let root = tempfile::tempdir().expect("a folder");
        let [temps, work, other] = ["temps", "work", "other"].map(|name| root.path().join(name));
        for folder in [&temps.join("one"), &work.join("inside"), &other] {
            fs::create_dir_all(folder).expect("a folder");
        }
        assert!(is_quiet(&work, &temps).expect("a look"));

        crate::pty::note_agent(&temps.join("one"), &work.join("inside")).expect("a note");

        assert!(!is_quiet(&work.join("inside"), &temps).expect("a look"));
        assert!(!is_quiet_within(&work, &temps).expect("a look"));
        assert!(is_quiet(&work, &temps).expect("a look"));
        assert!(is_quiet_within(&other, &temps).expect("a look"));
    }

    #[test]
    fn only_a_mount_in_the_folder_itself_counts() {
        #[cfg(target_os = "linux")]
        let places = [("/proc", true), ("/pro", false), ("/proc/self/fd", false)];
        #[cfg(target_os = "macos")]
        let places = [("/dev", true), ("/usr/bin", false)];
        for (folder, has) in places.into_iter().chain([("/", true)]) {
            assert_eq!(
                has_mount(Path::new(folder)).expect("a look"),
                has,
                "{folder}"
            );
        }
    }

    #[test]
    fn a_program_in_the_folder_is_a_visitor() {
        let folder = tempfile::tempdir().expect("a folder");
        let inside = folder.path().join("inside");
        fs::create_dir(&inside).expect("a folder");
        assert!(!has_visitor(folder.path()).expect("a look"));
        let mut program = std::process::Command::new("sleep");
        let program = program.arg("60").current_dir(&inside).spawn();
        let mut program = program.expect("a program");

        let found = has_visitor(folder.path());

        program.kill().expect("its end");
        program.wait().expect("its end");
        assert!(found.expect("a look"));
        assert!(!has_visitor(folder.path()).expect("a look"));
    }
}
