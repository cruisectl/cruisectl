//! A folder with one JSON file for each text that isn't in Jira yet.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use super::order::{Order, Place};
use super::record::{Version, write_through};
use crate::files::{remove_folder_if_there, remove_if_there};
use crate::paths::create_private_dir;

/// Of a file that isn't complete yet.
const PARTIAL: &str = "partial";

/// What such a file has in it: a version number, and the text with all that belongs to it.
pub(super) trait FileRecord: Serialize + DeserializeOwned {
    /// The newest version that this cruisectl can read.
    const NEWEST: u64;
    /// What the user reads when saving or removing it fails, such as "the change".
    const THIS: &str;
    /// The same for a file that can't be read, such as "a change of a story".
    const ONE: &str;
    /// The same for the whole folder, such as "your unsaved changes of stories".
    const ALL: &str;
    /// Whether saving fails if the old file could come back after a power cut.
    const MUST_LAST: bool;

    fn id(&self) -> Uuid;
}

/// The files of one profile. All functions block.
#[derive(Clone, Debug)]
pub(super) struct JsonFolder {
    pub path: PathBuf,
    pub order: Order,
}

impl JsonFolder {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            order: Order::default(),
        }
    }

    /// Removes everything, for the demo.
    pub fn clear(&self) -> io::Result<()> {
        remove_folder_if_there(&self.path)
    }

    /// Writes a new file and gives it the name of the old one, so a crash leaves
    /// one of the two.
    pub fn save<R: FileRecord>(&self, record: &R) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(record).map_err(|error| error.to_string())?;
        self.order.next(record.id(), || {
            self.write::<R>(record.id(), &bytes).map_err(|error| {
                format!(
                    "Could not save {} on this computer: {}. Check the disk space.",
                    R::THIS,
                    error.kind()
                )
            })
        })
    }

    fn write<R: FileRecord>(&self, id: Uuid, bytes: &[u8]) -> io::Result<()> {
        create_private_dir(&self.path)?;
        let (path, partial) = (self.file(id), self.path.join(format!("{id}.{PARTIAL}")));
        remove_if_there(&partial)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        let mut file = options.open(&partial)?;
        let written = write_through(&mut file, bytes).and_then(|()| fs::rename(&partial, &path));
        if written.is_err() {
            // The first error is the one that the user needs.
            let _ = fs::remove_file(&partial);
            return written;
        }
        // Without this, a power failure can bring back the old one.
        let lasts = File::open(&self.path).and_then(|folder| folder.sync_all());
        match lasts {
            Err(error) if !R::MUST_LAST => {
                tracing::warn!("could not make sure that a file lasts: {}", error.kind());
                Ok(())
            }
            lasts => lasts,
        }
    }

    pub fn remove<R: FileRecord>(&self, id: Uuid) -> Result<(), String> {
        self.remove_at::<R>(self.order.place(), id)
    }

    /// Several files need the same place, see [`Order::place`].
    pub fn remove_at<R: FileRecord>(&self, place: Place, id: Uuid) -> Result<(), String> {
        self.order.at(place, id, || {
            remove_if_there(&self.file(id)).map_err(|error| {
                format!(
                    "Could not remove {} from this computer: {}.",
                    R::THIS,
                    error.kind()
                )
            })
        })
    }

    /// All files in any order, and why others can't be read.
    pub fn all<R: FileRecord>(&self) -> (Vec<R>, Vec<String>) {
        let (mut records, mut problems) = (Vec::new(), Vec::new());
        let entries = match fs::read_dir(&self.path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return (records, problems),
            Err(error) => {
                let why = error.kind();
                problems.push(format!("cruisectl can't read {}: {why}.", R::ALL));
                return (records, problems);
            }
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.extension() != Some("json".as_ref()) {
                continue;
            }
            match read(&path) {
                Ok(record) => records.push(record),
                Err(why) => problems.push(format!(
                    "cruisectl can't read {}. {why} It's in {}.",
                    R::ONE,
                    path.display()
                )),
            }
        }
        (records, problems)
    }

    pub fn file(&self, id: Uuid) -> PathBuf {
        self.path.join(format!("{id}.json"))
    }

    /// Ends once one more than now waits for the disk, for longer than anyone waits
    /// for it.
    #[cfg(test)]
    pub fn until_too_late(&self) -> impl Future<Output = ()> + use<> {
        let order = self.order.clone();
        // At once, not when somebody polls it: the next one can be there by then.
        let count = order.count();
        async move {
            while order.count() == count {
                tokio::task::yield_now().await;
            }
            tokio::time::advance(std::time::Duration::from_secs(16)).await;
        }
    }
}

fn read<R: FileRecord>(path: &Path) -> Result<R, String> {
    let bytes = fs::read(path).map_err(|error| format!("{}.", error.kind()))?;
    // The text of the error can quote what the user wrote.
    let damaged = |_| "It is damaged.".to_string();
    let version: Version = serde_json::from_slice(&bytes).map_err(damaged)?;
    if version.version > R::NEWEST {
        return Err("It was made by a newer cruisectl. Please update.".into());
    }
    let record: R = serde_json::from_slice(&bytes).map_err(damaged)?;
    let name = path.file_stem().and_then(|stem| stem.to_str());
    if name != Some(&record.id().to_string()) {
        return Err("Its name doesn't fit.".into());
    }
    Ok(record)
}
