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
use crate::files::{is_missing, remove_folder_if_there, remove_if_there, was_never_there};
use crate::paths::create_private_dir;

/// Of a file that isn't complete yet.
const PARTIAL: &str = "partial";
/// The files are only read when the engine starts.
const START_AGAIN: &str = "Then run cruisectl stop and start cruisectl again.";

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
                    "Could not save {} on this computer: {}. Check the disk space and the folder {}.",
                    R::THIS,
                    error.kind(),
                    self.path.display()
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
        saved_if::<R>(File::open(&self.path).and_then(|folder| folder.sync_all()))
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
        match fs::read_dir(&self.path) {
            Ok(entries) => self.read(entries.map(|entry| entry.map(|entry| entry.path()))),
            Err(error) if error.kind() != ErrorKind::NotFound => {
                (Vec::new(), vec![self.unread(R::ALL, &error)])
            }
            Err(_) if was_never_there(&self.path) => (Vec::new(), Vec::new()),
            Err(_) => {
                let why = format!(
                    "cruisectl can't read {}: a link to them leads nowhere. Connect their disk or \
                     repair the link. {START_AGAIN} The folder is {}.",
                    R::ALL,
                    self.path.display()
                );
                (Vec::new(), vec![why])
            }
        }
    }

    /// The same for these files. An error is one of the folder.
    pub fn read<R: FileRecord>(
        &self,
        files: impl Iterator<Item = io::Result<PathBuf>>,
    ) -> (Vec<R>, Vec<String>) {
        let (mut records, mut problems, mut missed) = (Vec::new(), Vec::new(), None);
        for path in files {
            let path = match path {
                Ok(path) if path.extension() == Some("json".as_ref()) => path,
                Ok(_) => continue,
                Err(error) => {
                    missed = Some(error);
                    continue;
                }
            };
            match read(&path) {
                Ok(record) => records.push(record),
                Err(why) => problems.push(format!(
                    "cruisectl can't read {}: {why} The file is {}.",
                    R::ONE,
                    path.display()
                )),
            }
        }
        if let Some(error) = missed {
            problems.push(self.unread(&format!("some of {}", R::ALL), &error));
        }
        (records, problems)
    }

    /// The step comes before the folder, because a long line is cut at its end.
    fn unread(&self, what: &str, error: &io::Error) -> String {
        format!(
            "cruisectl can't read {what}: {}. Check their folder and its permissions. \
             {START_AGAIN} The folder is {}.",
            error.kind(),
            self.path.display()
        )
    }

    pub fn file(&self, id: Uuid) -> PathBuf {
        self.path.join(format!("{id}.json"))
    }

    /// Ends once one more than now waits for the disk, for longer than anyone waits
    /// for it.
    #[cfg(any(test, feature = "testing"))]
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

/// Whether a file counts as saved if this came of making sure that it lasts.
pub(super) fn saved_if<R: FileRecord>(lasts: io::Result<()>) -> io::Result<()> {
    match lasts {
        Err(error) if !R::MUST_LAST => {
            tracing::warn!("could not make sure that a file lasts: {}", error.kind());
            Ok(())
        }
        lasts => lasts,
    }
}

fn read<R: FileRecord>(path: &Path) -> Result<R, String> {
    let bytes = fs::read(path).map_err(|error| {
        format!(
            "{}. Check the file and its permissions. {START_AGAIN}",
            error.kind()
        )
    })?;
    // The text of the error can quote what the user wrote.
    let damaged = |_| "its file is damaged. Look in it for your words.".to_string();
    let version: Version = serde_json::from_slice(&bytes).map_err(damaged)?;
    if version.version > R::NEWEST {
        return Err("its file was made by a newer cruisectl. Please update.".into());
    }
    let record: R = serde_json::from_slice(&bytes).map_err(damaged)?;
    let name = format!("{}.json", record.id());
    if path.file_name() == Some(name.as_ref()) {
        return Ok(record);
    }
    Err(if is_missing(&path.with_file_name(&name)) {
        format!("its file has a wrong name. Rename it to {name}. {START_AGAIN}")
    } else {
        // Renaming it would replace that one.
        format!(
            "its file should be called {name}, but that one is there too. Compare them and delete one."
        )
    })
}
