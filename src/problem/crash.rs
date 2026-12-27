//! The last crash of the window, which the report can still name later.
//!
//! The window can't show anything any more by then, and nobody else sees it crash. The
//! engine writes its crashes into its log.

use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::panic::Location;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::build::Build;
use super::place::Place;
use super::{Part, Words};
use crate::cli::VERSION;
use crate::files;
use crate::paths::Paths;

pub(super) const TITLE: &str = "Last crash of the window";
const FILE: &str = "last-crash.json";
/// Far more than one needs.
const MOST: u64 = 16 * 1024;
/// Half a file that is older is not being written any more.
const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);

/// When and where it was. The message can hold any data, so it isn't kept.
#[derive(Debug, Serialize, Deserialize)]
pub struct Crash {
    at: Timestamp,
    version: String,
    place: Option<String>,
}

impl Crash {
    /// One that happens right now.
    pub fn now(place: Option<&Location>) -> Self {
        let place = place.and_then(|place| Place::read(&place.to_string()));
        Self {
            at: Timestamp::now(),
            version: VERSION.into(),
            place: place.map(|place| place.to_string()),
        }
    }

    /// In our code or in that of a library, without the folders of the user.
    pub fn place(&self) -> Option<&str> {
        self.place.as_deref()
    }

    /// Takes the place of the one before.
    pub fn keep(&self, data_dir: &Path) -> io::Result<()> {
        let file = file_in(data_dir);
        files::replace_at_once(&file, serde_json::to_vec(self)?)?;
        // From a crash whose disk was too slow.
        files::remove_leftovers(&file, ABANDONED);
        Ok(())
    }
}

fn file_in(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

pub(super) fn part(paths: &Paths) -> Part {
    let mut text = Vec::new();
    let file = File::open(file_in(&paths.data_dir));
    match file.and_then(|file| file.take(MOST).read_to_end(&mut text)) {
        Ok(_) => words(&text).unwrap_or_else(|| {
            let why = "there was one, but the file about it is damaged";
            Part::only(TITLE, why)
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => Part::only(TITLE, "none was saved"),
        Err(error) => Part::only(TITLE, Words::unread(error.kind())),
    }
}

/// Somebody can have changed the file, so only what looks like a kept crash is shown.
fn words(text: &[u8]) -> Option<Part> {
    let crash: Crash = serde_json::from_slice(text).ok()?;
    let place = match &crash.place {
        Some(place) => Words::of(&[&Place::read_short(place)?]),
        None => "not known".into(),
    };
    let mut part = Part::new(TITLE);
    part.say("When", Words::time(crash.at));
    part.say("Where", place);
    part.say("Version", Words::of(&[&Build::read(&crash.version)?]));
    Some(part)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::time::SystemTime;

    use tempfile::TempDir;
    use uuid::Uuid;

    use super::super::tests::{paths, write};
    use super::*;

    fn said(paths: &Paths) -> Vec<String> {
        let lines = part(paths).lines;
        lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_kept_crash_is_in_the_report() {
        let folder = TempDir::new().expect("temp dir");
        let paths = paths(folder.path());
        assert_eq!(said(&paths), ["none was saved"]);
        fs::create_dir_all(&paths.data_dir).expect("create");

        Crash::now(None).keep(&paths.data_dir).expect("keep");
        assert!(said(&paths).contains(&"Where: not known".into()));
        let here = Location::caller();
        let crash = Crash::now(Some(here));
        crash.keep(&paths.data_dir).expect("keep");

        let at = Words::time(crash.at);
        let expected = [
            format!("When: {at}"),
            format!("Where: src/problem/crash.rs:{}", here.line()),
            format!("Version: {VERSION}"),
        ];
        assert_eq!(said(&paths), expected);
        let files = fs::read_dir(&paths.data_dir).expect("read").count();
        assert_eq!(files, 1, "only the last one is kept");
    }

    /// Such as from a program that had to end before the disk was ready.
    #[test]
    fn nothing_stays_behind_beside_the_last_crash() {
        let folder = TempDir::new().expect("temp dir");
        let paths = paths(folder.path());
        let half = paths
            .data_dir
            .join(format!("last-crash.{}.new", Uuid::new_v4()));
        write(&half, "{");
        let half = File::options().write(true).open(half).expect("open");
        let old = SystemTime::now() - 2 * ABANDONED;
        half.set_modified(old).expect("set the time");

        Crash::now(None).keep(&paths.data_dir).expect("keep");

        let files = fs::read_dir(&paths.data_dir).expect("read");
        let files: Vec<_> = files.map(|file| file.expect("entry").file_name()).collect();
        assert_eq!(files, ["last-crash.json"]);
        let file = fs::metadata(file_in(&paths.data_dir)).expect("metadata");
        assert_eq!(file.permissions().mode() & 0o777, 0o600);

        // One that can't take its place doesn't stay either.
        fs::remove_file(file_in(&paths.data_dir)).expect("remove");
        fs::create_dir(file_in(&paths.data_dir)).expect("create");
        let failed = Crash::now(None).keep(&paths.data_dir);
        assert!(failed.is_err());
        assert_eq!(fs::read_dir(&paths.data_dir).expect("read").count(), 1);
    }

    #[test]
    fn a_crash_in_a_library_is_kept_without_the_folder_of_the_user() {
        let folder = TempDir::new().expect("temp dir");
        let paths = paths(folder.path());
        fs::create_dir_all(&paths.data_dir).expect("create");
        for (place, shown) in [
            (
                "/home/alex/.cargo/registry/src/index/tokio-1.2.3/src/a.rs:5:9",
                "tokio-1.2.3/src/a.rs:5",
            ),
            ("/home/alex/work/lib.rs:5:9", "a place outside of cruisectl"),
        ] {
            let place = Place::read(place).map(|place| place.to_string());
            let crash = Crash {
                place,
                ..Crash::now(None)
            };
            crash.keep(&paths.data_dir).expect("keep");

            let shown = format!("Where: {shown}");
            assert!(said(&paths).contains(&shown), "{:?}", said(&paths));
            let kept = fs::read_to_string(file_in(&paths.data_dir)).expect("read");
            assert!(!kept.contains("alex"), "{kept}");
        }
    }

    #[test]
    fn a_damaged_file_does_not_mean_that_there_was_no_crash() {
        let folder = TempDir::new().expect("temp dir");
        let paths = paths(folder.path());
        let with = |at: &str, version: &str, place: &str| {
            format!(r#"{{"at":"{at}","version":"{version}","place":"{place}"}}"#)
        };
        let (at, place) = ("2026-12-27T10:00:00Z", "src/a.rs:5");
        write(&file_in(&paths.data_dir), &with(at, "0.1.0", place));
        assert_eq!(said(&paths).len(), 3);

        for text in [
            String::new(),
            "secret".into(),
            with("secret", "0.1.0", place),
            with(at, "secret", place),
            with(at, "0.1.0", "a secret"),
            with(at, "0.1.0", "/home/secret/src/a.rs:5"),
            with(at, "0.1.0", "alex.doe/secret-project.rs:5"),
            with(at, "0.1.0", "src/../secret.rs:5"),
            " ".repeat(20_000) + &with(at, "0.1.0", place),
        ] {
            write(&file_in(&paths.data_dir), &text);
            let damaged = "there was one, but the file about it is damaged";
            assert_eq!(said(&paths), [damaged], "{text}");
        }
    }
}
