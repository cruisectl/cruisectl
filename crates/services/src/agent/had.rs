//! Which logins the agents of a work had.
//!
//! An agent can have put its login into a file that is only looked at days later. By then the
//! login can be another one, and the engine a new one. So this stays as long as the
//! conversations of the work, in a folder that no agent sees. It doesn't hold the logins.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use super::home::Folders;
use super::leak::LoginValues;
use crate::domain::work::WorkId;
use crate::paths::create_private_dir;

/// The file beside the conversations of a work.
pub(super) const HAD_LOGINS: &str = "had-logins";

/// Adds what an agent of this work gets or has made. **Call it before the agent gets its
/// login, and before there is a folder for its conversation**, also if it needs none: a
/// conversation without the file means that nobody knows them any more.
pub(super) fn note(folders: &Folders, work: &WorkId, logins: &LoginValues) -> io::Result<()> {
    create_private_dir(&folders.of_work(work))?;
    let mut options = OpenOptions::new();
    let options = options.read(true).append(true).create(true).mode(0o600);
    let mut file = options.open(file_of(folders, work))?;
    file.lock()?;
    let new = logins.lines_beside(&read(&mut file)?);
    if new.is_empty() {
        return Ok(());
    }
    let before = file.metadata()?.len();
    let written = file.write_all(new.as_bytes());
    let written = written.and_then(|()| file.sync_all());
    if written.is_err() {
        // With half a line, nobody could read the others.
        let _ = file.set_len(before);
    }
    written
}

/// All that were noted. It is an error if an agent has worked and nothing is noted.
pub(super) fn of_work(folders: &Folders, work: &WorkId) -> io::Result<LoginValues> {
    noted_in(&folders.of_work(work))
}

/// Why nobody knows all logins that agents had.
pub(super) enum Unknown {
    /// With the file or folder that can't be read.
    Unreadable(PathBuf, io::Error),
    /// There is a conversation in this folder, and nothing says which logins its agent had.
    NotNoted(PathBuf),
}

/// All that were noted for any work.
pub(super) fn of_all(folders: &Folders) -> Result<LoginValues, Unknown> {
    let works = folders.works();
    let of_works = |error| Unknown::Unreadable(works.clone(), error);
    let entries = match fs::read_dir(&works) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(LoginValues::default()),
        entries => entries.map_err(of_works)?,
    };
    let mut all = LoginValues::default();
    for entry in entries {
        let folder = entry.map_err(of_works)?.path();
        // A file manager can have put a file there.
        if !fs::metadata(&folder).map_err(of_works)?.is_dir() {
            continue;
        }
        let noted = noted_in(&folder).map_err(|error| match error.kind() {
            ErrorKind::NotFound => Unknown::NotNoted(folder.clone()),
            _ => Unknown::Unreadable(folder.join(HAD_LOGINS), error),
        })?;
        all = all.and(noted);
    }
    Ok(all)
}

fn noted_in(folder: &Path) -> io::Result<LoginValues> {
    match File::open(folder.join(HAD_LOGINS)) {
        Ok(mut file) => {
            file.lock_shared()?;
            read(&mut file)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if has_conversation(folder)? {
                return Err(error);
            }
            Ok(LoginValues::default())
        }
        Err(error) => Err(error),
    }
}

pub(super) fn file_of(folders: &Folders, work: &WorkId) -> PathBuf {
    folders.of_work(work).join(HAD_LOGINS)
}

fn read(file: &mut File) -> io::Result<LoginValues> {
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    LoginValues::parse(&text).ok_or_else(|| ErrorKind::InvalidData.into())
}

fn has_conversation(folder: &Path) -> io::Result<bool> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        entries => entries?,
    };
    for entry in entries {
        if entry?.file_type()?.is_dir() {
            return Ok(true);
        }
    }
    Ok(false)
}
