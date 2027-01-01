//! Files that only their owner can read, and that are never there in half.

use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::Duration;

use uuid::Uuid;

/// Whether there is surely no such file.
pub fn is_missing(file: &Path) -> bool {
    matches!(file.symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound)
}

/// Whether nothing was ever at a path that could not be found. Otherwise a link on the way
/// leads nowhere, such as to a disk that isn't connected, and hides what is there.
pub fn was_never_there(path: &Path) -> bool {
    let mut on_the_way = path.ancestors();
    let there = on_the_way.find(|path| path.symlink_metadata().is_ok());
    there.is_some_and(Path::is_dir)
}

/// For the user, about a file that the engine needs.
pub fn unusable(path: &Path, why: &io::Error) -> String {
    let path = path.display();
    format!("Could not use {path}: {why}. Check the folder and its permissions.")
}

/// Deletes a file. If there is none, that is fine too.
pub fn remove_if_there(file: &Path) -> io::Result<()> {
    unless_missing(fs::remove_file(file))
}

/// Deletes a folder with everything in it. If there is none, that is fine too.
pub fn remove_folder_if_there(folder: &Path) -> io::Result<()> {
    unless_missing(fs::remove_dir_all(folder))
}

fn unless_missing(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

/// Fails if there is one already.
pub fn create(file: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    let created = private().open(file)?;
    if let Err(error) = write(&created, text.as_ref()) {
        // Half a file helps nobody, and the first error says more.
        let _ = fs::remove_file(file);
        return Err(error);
    }
    save_folder(file);
    Ok(())
}

/// Puts a new file in the place of the old one, if there is one.
pub fn replace(file: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    replace_if(file, text, || Ok(true)).map(drop)
}

/// The same, but once the new file is on the disk, `is_fine` can still say no. Then the
/// old one stays, and this is `false`.
pub fn replace_if(
    file: &Path,
    text: impl AsRef<[u8]>,
    is_fine: impl FnOnce() -> io::Result<bool>,
) -> io::Result<bool> {
    let new = file.with_extension(format!("{}.new", Uuid::new_v4()));
    create(&new, text)?;
    let replaced = is_fine().and_then(|is_fine| {
        if is_fine {
            fs::rename(&new, file)?;
        }
        Ok(is_fine)
    });
    if !matches!(replaced, Ok(true)) {
        let _ = fs::remove_file(&new);
        return replaced;
    }
    save_folder(file);
    Ok(true)
}

/// Like [`replace`], but doesn't wait until the disk has the file, for a program that is
/// about to end. After a power cut, it can be damaged.
pub fn replace_at_once(file: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    let new = file.with_extension(format!("{}.new", Uuid::new_v4()));
    let created = private().open(&new)?;
    let replaced = fill(&created, text.as_ref()).and_then(|()| fs::rename(&new, file));
    if replaced.is_err() {
        let _ = fs::remove_file(&new);
    }
    replaced
}

/// Removes what [`replace`] left behind for this file when the program ended
/// halfway. A younger one can be from another window that is writing right now.
pub fn remove_leftovers(file: &Path, age: Duration) {
    let (Some(folder), Some(name)) = (file.parent(), file.file_stem()) else {
        return;
    };
    let is_ours = |other: &str| {
        let id = name.to_str().and_then(|name| other.strip_prefix(name));
        let id = id.and_then(|id| id.strip_prefix('.')?.strip_suffix(".new"));
        id.is_some_and(|id| Uuid::try_parse(id).is_ok())
    };
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let changed = entry.metadata().and_then(|metadata| metadata.modified());
        // One from the future has no age, so it stays.
        let is_old = changed.is_ok_and(|at| at.elapsed().is_ok_and(|elapsed| elapsed >= age));
        if is_old && entry.file_name().to_str().is_some_and(is_ours) {
            // The next start tries again.
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// For a new file.
fn private() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    options
}

fn write(file: &File, text: &[u8]) -> io::Result<()> {
    fill(file, text)?;
    file.sync_all()
}

fn fill(mut file: &File, text: &[u8]) -> io::Result<()> {
    // The umask may have taken away the owner's rights too.
    file.set_permissions(Permissions::from_mode(0o600))?;
    file.write_all(text)
}

/// Only then does the name of the file surely survive a power cut. The file is
/// there in any case, so it's no failure if this doesn't work.
fn save_folder(file: &Path) {
    let folder = file.parent().unwrap_or(Path::new("/"));
    if let Err(error) = File::open(folder).and_then(|folder| folder.sync_all()) {
        tracing::warn!("could not save the folder of a file: {}", error.kind());
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn only_a_missing_file_is_no_failure() {
        let home = TempDir::new().expect("temp dir");
        let (file, folder) = (home.path().join("a.toml"), home.path().join("a"));
        create(&file, "one").expect("should create");
        fs::create_dir(&folder).expect("a folder");
        create(&folder.join("b.toml"), "two").expect("should create");

        remove_if_there(&folder).expect_err("a folder is no file");
        remove_folder_if_there(&file).expect_err("a file is no folder");
        assert!(file.exists() && folder.exists());

        for _ in 0..2 {
            remove_if_there(&file).expect("gone");
            remove_folder_if_there(&folder).expect("gone");
            assert!(!file.exists() && !folder.exists());
        }
    }

    #[test]
    fn behind_a_link_that_leads_nowhere_something_can_be() {
        let home = TempDir::new().expect("temp dir");
        let path = |name: &str| home.path().join(name);
        std::os::unix::fs::symlink("/not/there", path("link")).expect("link");
        fs::create_dir(path("folder")).expect("a folder");
        std::os::unix::fs::symlink(path("folder"), path("fine")).expect("link");
        for name in ["a", "a/b/c", "folder/a/b", "fine/a"] {
            assert!(was_never_there(&path(name)), "{name}");
        }
        for name in ["link", "link/a/b"] {
            assert!(!was_never_there(&path(name)), "{name}");
        }
    }

    /// Files can be made in such a folder, but nobody can open it to save it.
    #[test]
    fn a_folder_that_cannot_be_saved_is_no_failure() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.toml");
        let set = |mode| {
            let mode = Permissions::from_mode(mode);
            fs::set_permissions(folder.path(), mode).expect("chmod");
        };
        set(0o300);

        let created = create(&file, "one");
        let replaced = replace(&file, "two");

        set(0o700);
        created.expect("should create");
        replaced.expect("should replace");
        assert_eq!(fs::read_to_string(&file).expect("read"), "two");
        assert_eq!(fs::read_dir(folder.path()).expect("list").count(), 1);
    }

    /// To write and to save the new one takes the longest, so that comes first.
    #[test]
    fn the_last_look_comes_after_the_new_file_is_written() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.toml");
        create(&file, "one").expect("create");
        let count = || fs::read_dir(folder.path()).expect("list").count();

        for (is_fine, text) in [(false, "one"), (true, "two")] {
            let replaced = replace_if(&file, "two", || {
                assert_eq!(count(), 2, "the new one is there");
                Ok(is_fine)
            });

            assert_eq!(replaced.expect("no failure"), is_fine);
            assert_eq!(fs::read_to_string(&file).expect("read"), text);
            assert_eq!(count(), 1, "nothing is left behind");
        }

        let failed = replace_if(&file, "three", || Err(ErrorKind::NotFound.into()));
        failed.expect_err("should fail");
        assert_eq!(
            (count(), &*fs::read_to_string(&file).expect("read")),
            (1, "two")
        );
    }

    #[test]
    fn only_old_leftovers_of_the_same_file_are_removed() {
        const HOUR: Duration = Duration::from_secs(60 * 60);
        let folder = TempDir::new().expect("temp dir");
        let make = |name: &str, age: Duration| {
            let file = File::create(folder.path().join(name)).expect("create");
            file.set_modified(SystemTime::now() - age).expect("age");
        };
        let id = Uuid::new_v4();
        let stay = [
            "panes.json".to_string(),
            "panes.new".to_string(),
            "panes.mine.new".to_string(),
            format!("panes.{id}.json"),
            format!("others.{id}.new"),
        ];
        for name in &stay {
            make(name, 3 * HOUR);
        }
        make(&format!("panes.{id}.new"), 3 * HOUR);
        let young = format!("panes.{}.new", Uuid::new_v4());
        make(&young, HOUR);

        remove_leftovers(&folder.path().join("panes.json"), 2 * HOUR);

        let left = fs::read_dir(folder.path()).expect("list").flatten();
        let name = |entry: fs::DirEntry| entry.file_name().into_string().expect("text");
        let mut left: Vec<_> = left.map(name).collect();
        left.sort();
        let mut expected = stay.to_vec();
        expected.push(young);
        expected.sort();
        assert_eq!(left, expected);
    }
}
