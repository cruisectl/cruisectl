//! The last crash of the window, kept so that the report can still name it later.
//!
//! The window can't show anything any more by then, and nobody else sees it crash. The
//! engine writes its crashes into its log.

mod place;

use std::io;
use std::panic::Location;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::files;
pub use place::Place;

const FILE: &str = "last-crash.json";
/// Half a file that is older is not being written any more.
const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);

/// When and where it was. The message can hold any data, so it isn't kept.
#[derive(Debug, Serialize, Deserialize)]
pub struct Crash {
    pub at: Timestamp,
    pub version: String,
    /// In our code or in that of a library, without the folders of the user.
    pub place: Option<String>,
}

impl Crash {
    /// One that happens right now, in this version of the program.
    pub fn now(place: Option<&Location>, version: &str) -> Self {
        let place = place.and_then(|place| Place::read(&place.to_string()));
        Self {
            at: Timestamp::now(),
            version: version.into(),
            place: place.map(|place| place.to_string()),
        }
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

/// Where the last one is.
pub fn file_in(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::os::unix::fs::PermissionsExt;
    use std::time::SystemTime;

    use tempfile::TempDir;
    use uuid::Uuid;

    use super::*;

    /// Such as from a program that had to end before the disk was ready.
    #[test]
    fn nothing_stays_behind_beside_the_last_crash() {
        let folder = TempDir::new().expect("temp dir");
        let folder = folder.path();
        let half = folder.join(format!("last-crash.{}.new", Uuid::new_v4()));
        fs::write(&half, "{").expect("write");
        let half = File::options().write(true).open(half).expect("open");
        let old = SystemTime::now() - 2 * ABANDONED;
        half.set_modified(old).expect("set the time");

        Crash::now(None, "0.1.0").keep(folder).expect("keep");

        let files = fs::read_dir(folder).expect("read");
        let files: Vec<_> = files.map(|file| file.expect("entry").file_name()).collect();
        assert_eq!(files, ["last-crash.json"]);
        let file = fs::metadata(file_in(folder)).expect("metadata");
        assert_eq!(file.permissions().mode() & 0o777, 0o600);

        // One that can't take its place doesn't stay either.
        fs::remove_file(file_in(folder)).expect("remove");
        fs::create_dir(file_in(folder)).expect("create");
        let failed = Crash::now(None, "0.1.0").keep(folder);
        assert!(failed.is_err());
        assert_eq!(fs::read_dir(folder).expect("read").count(), 1);
    }
}
