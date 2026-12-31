//! Reads the originals of files that a work folder gets from the user's folder of the repo.

use std::fs::{Metadata, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use rustix::io::Errno;

use super::error::GitError;
use super::files::{is_missing, on_disk};
use super::not_given::{NotGiven, WhyNot};
use super::private::is_private;
use super::walk::Place;

/// In bytes, of one file.
pub(super) const MOST: u64 = 5 * 1024 * 1024;
/// Of all files together, since they are in memory until each one is known to be fine.
const MOST_TOGETHER: u64 = 10 * MOST;
/// So much of a file tells whether there is a key in it.
pub(super) const START: usize = 64 * 1024;

/// A new file, as somebody has named it.
pub(super) struct Copy {
    pub path: PathBuf,
    pub is_program: bool,
    pub may_be_secret: bool,
}

struct Original {
    copy: Copy,
    text: Vec<u8>,
}

/// Copies these files to the same paths in `to`, unless one of them, or one in `not`, can't
/// be copied.
pub(super) async fn copy_all(
    from: &Path,
    paths: &[PathBuf],
    to: &Path,
    not: Vec<(PathBuf, WhyNot)>,
) -> Result<Vec<Copy>, GitError> {
    let (from, to, paths) = (from.to_path_buf(), to.to_path_buf(), paths.to_vec());
    let found = on_disk(move || find_all(&from, paths, not)).await?;
    // Links are followed only until here, since anybody could change one meanwhile.
    on_disk(move || {
        let originals = read_all(found)?;
        let place = Place::open(&to).map_err(|error| GitError::file(&to, &error))?;
        let copies = originals.into_iter().map(|original| {
            let written = write(&place, &original);
            written.map_err(|error| GitError::file(to.join(&original.copy.path), &error))?;
            Ok(original.copy)
        });
        copies.collect()
    })
    .await
}

type Not = Vec<(PathBuf, WhyNot)>;

/// The user's folder of the repo.
struct Found {
    place: Place,
    /// Its path, for messages.
    root: PathBuf,
    /// As they are named, and where in the folder they really are.
    files: Vec<(PathBuf, PathBuf)>,
    not: Not,
}

fn find_all(from: &Path, paths: Vec<PathBuf>, mut not: Not) -> Result<Found, GitError> {
    let failed = |error: io::Error| GitError::file(from, &error);
    let root = from.canonicalize().map_err(failed)?;
    let place = Place::open(&root).map_err(failed)?;
    let mut files = Vec::new();
    for path in paths {
        if not.iter().any(|(other, _)| *other == path) {
            continue;
        }
        match root.join(&path).canonicalize() {
            Ok(real) => match real.strip_prefix(&root) {
                Ok(inside) if !has_git(inside) => files.push((path, inside.to_path_buf())),
                _ => not.push((path, WhyNot::Outside)),
            },
            Err(error) if is_missing(&error) => not.push((path, WhyNot::Missing)),
            Err(error) => return Err(GitError::file(root.join(path), &error)),
        }
    }
    Ok(Found {
        place,
        root,
        files,
        not,
    })
}

pub(super) fn has_git(path: &Path) -> bool {
    path.iter().any(|part| part.eq_ignore_ascii_case(".git"))
}

fn read_all(found: Found) -> Result<Vec<Original>, GitError> {
    let Found {
        place,
        root,
        files,
        mut not,
    } = found;
    let mut originals = Vec::new();
    let mut size = 0;
    for (path, inside) in files {
        let read = match read(&place, &inside) {
            Err(error) if is_missing(&error) => Err(WhyNot::Missing),
            read => read.map_err(|error| GitError::file(root.join(&path), &error))?,
        };
        match read {
            Ok((text, _)) if size + text.len() as u64 > MOST_TOGETHER => {
                not.push((path, WhyNot::TooLarge));
            }
            Ok((text, data)) => {
                size += text.len() as u64;
                let start = &text[..text.len().min(START)];
                let copy = Copy {
                    // A link can have a harmless name.
                    may_be_secret: is_private(&path, start) || is_private(&inside, start),
                    is_program: data.permissions().mode() & 0o100 != 0,
                    path,
                };
                originals.push(Original { copy, text });
            }
            Err(why) => not.push((path, why)),
        }
    }
    if not.is_empty() {
        Ok(originals)
    } else {
        Err(NotGiven(not).into())
    }
}

/// What the system says if somebody opens a socket like a file.
#[cfg(target_os = "macos")]
const SOCKET: Errno = Errno::OPNOTSUPP;
#[cfg(not(target_os = "macos"))]
const SOCKET: Errno = Errno::NXIO;

/// All facts come from the open file, since another one could be there by now.
fn read(root: &Place, path: &Path) -> io::Result<Result<(Vec<u8>, Metadata), WhyNot>> {
    if path.as_os_str().is_empty() {
        // A link can lead to the repo itself.
        return Ok(Err(WhyNot::NoFile));
    }
    let file = match root.file(path) {
        // Nobody can open a socket.
        Err(error) if Errno::from_io_error(&error) == Some(SOCKET) => {
            return Ok(Err(WhyNot::NoFile));
        }
        file => file?,
    };
    let data = file.metadata()?;
    if !data.is_file() {
        return Ok(Err(WhyNot::NoFile));
    }
    let mut text = Vec::new();
    file.take(MOST + 1).read_to_end(&mut text)?;
    if text.len() as u64 > MOST {
        return Ok(Err(WhyNot::TooLarge));
    }
    Ok(Ok((text, data)))
}

fn write(to: &Place, original: &Original) -> io::Result<()> {
    let mut file = to.create(&original.copy.path)?;
    file.set_permissions(rights(original.copy.is_program))?;
    file.write_all(&original.text)?;
    // Half a copy after a power cut would look like one that somebody has changed.
    file.sync_all()
}

/// Only the user can read a copy.
pub(super) fn rights(is_program: bool) -> Permissions {
    Permissions::from_mode(if is_program { 0o700 } else { 0o600 })
}
