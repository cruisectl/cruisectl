//! Writes a file for the user, whose name they chose.

use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::files::{is_missing, replace, replace_if};
use crate::ui::text::clean;

/// What a report is written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Csv,
}

impl Format {
    pub fn ending(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Csv => "csv",
        }
    }

    /// As the name of the file says.
    pub fn of(file: &Path) -> Option<Self> {
        let ending = file.extension()?.to_str()?;
        let mut all = [Self::Markdown, Self::Csv].into_iter();
        all.find(|format| format.ending().eq_ignore_ascii_case(ending))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct NewFile {
    pub path: PathBuf,
    pub text: String,
    /// Whether the user wants it in the place of the one that is there.
    pub replaces: bool,
}

/// The text can be long, and it is nobody's business.
impl fmt::Debug for NewFile {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("NewFile")
            .field("path", &self.path)
            .field("length", &self.text.len())
            .field("replaces", &self.replaces)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    Done,
    /// There is another one, which stays as it is.
    IsThere,
}

/// Only the user can read it, and it is never there in half. The error is for the user.
pub fn save(file: &NewFile) -> Result<Saved, String> {
    let NewFile {
        path,
        text,
        replaces,
    } = file;
    let shown = clean(&path.to_string_lossy());
    if path.is_dir() {
        return Err(format!("{shown} is a folder. Choose another name."));
    }
    if !replaces && !is_missing(path) {
        return Ok(Saved::IsThere);
    }
    let written = if *replaces {
        replace(path, text).map(|()| true)
    } else {
        // Somebody else can have made one in the meantime.
        replace_if(path, text, || Ok(is_missing(path)))
    };
    let folder = path.parent().unwrap_or(Path::new("/"));
    let folder = clean(&folder.to_string_lossy());
    match written {
        Ok(true) => Ok(Saved::Done),
        Ok(false) => Ok(Saved::IsThere),
        Err(error) => Err(match error.kind() {
            ErrorKind::NotFound => {
                format!("The folder {folder} isn't there. Create it or choose another one.")
            }
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
                format!("You can't write in {folder}. Choose another folder.")
            }
            kind => format!("{shown} could not be saved: {kind}."),
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use tempfile::TempDir;

    use super::*;

    fn file(folder: &TempDir, name: &str) -> NewFile {
        NewFile {
            path: folder.path().join(name),
            text: "# 2026-12-01\n".into(),
            replaces: false,
        }
    }

    #[test]
    fn a_new_file_is_only_for_its_owner() {
        let folder = TempDir::new().expect("a folder");
        let file = file(&folder, "week.md");

        assert_eq!(save(&file), Ok(Saved::Done));

        assert_eq!(fs::read_to_string(&file.path).expect("read"), file.text);
        let mode = file.path.metadata().expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(fs::read_dir(folder.path()).expect("list").count(), 1);
    }

    #[test]
    fn another_file_is_only_replaced_if_the_user_wants_it() {
        let folder = TempDir::new().expect("a folder");
        let new = file(&folder, "week.md");
        fs::write(&new.path, "mine").expect("write");

        assert_eq!(save(&new), Ok(Saved::IsThere));
        assert_eq!(fs::read_to_string(&new.path).expect("read"), "mine");

        let wanted = NewFile {
            replaces: true,
            ..new
        };
        assert_eq!(save(&wanted), Ok(Saved::Done));
        assert_eq!(fs::read_to_string(&wanted.path).expect("read"), wanted.text);
    }

    #[test]
    fn a_link_that_leads_nowhere_is_a_file_too() {
        let folder = TempDir::new().expect("a folder");
        let new = file(&folder, "week.md");
        std::os::unix::fs::symlink("nowhere", &new.path).expect("link");

        assert_eq!(save(&new), Ok(Saved::IsThere));
    }

    #[test]
    fn a_folder_that_isnt_there_is_named() {
        let folder = TempDir::new().expect("a folder");
        let why = save(&file(&folder, "old/week.md")).expect_err("no folder");
        let old = folder.path().join("old");
        let expected = format!("The folder {} isn't there.", old.display());
        assert!(why.starts_with(&expected), "{why}");
        assert!(!old.exists());
    }

    #[test]
    fn a_folder_is_never_replaced() {
        let folder = TempDir::new().expect("a folder");
        fs::create_dir(folder.path().join("week.md")).expect("a folder");
        for replaces in [false, true] {
            let new = NewFile {
                replaces,
                ..file(&folder, "week.md")
            };
            let why = save(&new).expect_err("a folder");
            assert!(why.contains("is a folder"), "{why}");
        }
    }

    #[test]
    fn the_text_stays_out_of_debug() {
        let folder = TempDir::new().expect("a folder");
        let text = format!("{:?}", file(&folder, "week.md"));
        assert!(!text.contains("2026"), "{text}");
    }
}
