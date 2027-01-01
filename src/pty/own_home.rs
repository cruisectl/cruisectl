//! An empty home folder for a program in the sandbox of macOS.
//!
//! On Linux, the home of the user looks empty but for what the program may see. macOS can't show
//! that, and programs take an error there as a reason to stop. So they get another one, where
//! links lead to the same folders: `cargo` only works if it finds `~/.rustup`, for example.

use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

/// Makes it in `temp`, a new one each time, since an agent could have put a link into the place of
/// an earlier one. `shown` are the real paths of what the program may see.
pub(super) fn make(temp: &Path, home: &Path, shown: &[PathBuf]) -> io::Result<PathBuf> {
    let own = tempfile::Builder::new().prefix("home-").tempdir_in(temp)?;
    // Without one, nothing is in there.
    if let Ok(home) = home.canonicalize() {
        link(own.path(), &home, shown)?;
    }
    // It goes with all that is in `temp`.
    Ok(own.keep())
}

fn link(own: &Path, home: &Path, shown: &[PathBuf]) -> io::Result<()> {
    let in_home = |path: &PathBuf| path.strip_prefix(home).ok().map(Path::to_path_buf);
    let mut names: Vec<_> = shown.iter().filter_map(in_home).collect();
    names.sort();
    let mut linked: Option<PathBuf> = None;
    for name in names {
        // A link in a folder that is a link itself would get into the folder of the user.
        let is_there = |linked: &PathBuf| name.starts_with(linked);
        if name.as_os_str().is_empty() || linked.as_ref().is_some_and(is_there) {
            continue;
        }
        let place = own.join(&name);
        if let Some(around) = place.parent() {
            fs::create_dir_all(around)?;
        }
        symlink(home.join(&name), &place)?;
        linked = Some(name);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_only_links_to_what_may_be_seen() {
        let root = tempfile::tempdir().expect("a folder");
        let root = root.path().canonicalize().expect("a path");
        let [temp, home] = ["temp", "home"].map(|name| root.join(name));
        for folder in [
            "temp",
            "home/.cargo/bin",
            "home/.rustup/bin",
            "home/mine",
            "tools",
        ] {
            fs::create_dir_all(root.join(folder)).expect("a folder");
        }
        let shown = [
            home.join(".rustup/bin"),
            home.join(".rustup"),
            home.join(".cargo/bin"),
            root.join("tools"),
        ];

        let own = make(&temp, &home, &shown).expect("should be made");

        let count = |folder: &Path| fs::read_dir(folder).expect("a folder").count();
        assert_eq!((count(&own), count(&own.join(".cargo"))), (2, 1));
        let real = |name: &str| own.join(name).canonicalize().expect("a path");
        assert_eq!(real(".rustup"), home.join(".rustup"));
        assert_eq!(real(".cargo/bin"), home.join(".cargo/bin"));
        // The folder around it is its own.
        assert_eq!(real(".cargo"), own.join(".cargo"));
        // Nothing was put into those of the user.
        assert_eq!(count(&home.join(".rustup/bin")), 0);
        assert_ne!(make(&temp, &home, &shown).expect("should be made"), own);
    }
}
