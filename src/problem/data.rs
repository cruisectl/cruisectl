//! The database of the profile.

use super::{Part, Words};
use crate::paths::Paths;
use crate::store::look::{Look, NEWEST, look};

pub(super) const TITLE: &str = "Data";

pub(super) fn part(paths: &Paths) -> Part {
    let mut part = Part::new(TITLE);
    let found = look(&paths.database);
    part.say(
        "Database",
        found.map_or_else(|error| Words::unread(error.kind()), |found| words(&found)),
    );
    part
}

fn words(found: &Look) -> Words {
    match found {
        Look::Missing => "there is none yet".into(),
        Look::Empty => "the file is empty".into(),
        Look::Other => "the file isn't a database".into(),
        Look::CutOff(version) => Words::of(&[
            &"version ",
            version,
            &", but the end of the file is missing",
        ]),
        Look::Version(version) if usize::try_from(*version) == Ok(NEWEST) => {
            Words::of(&[&"version ", version, &", as expected"])
        }
        Look::Version(version) => Words::of(&[
            &"version ",
            version,
            &", but this cruisectl expects ",
            &NEWEST,
        ]),
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};

    use tempfile::TempDir;

    use super::super::tests::paths;
    use super::*;
    use crate::store::Store;

    #[test]
    fn a_database_that_is_cut_off_is_not_fine() {
        let folder = TempDir::new().expect("temp dir");
        let paths = paths(folder.path());
        fs::create_dir_all(&paths.data_dir).expect("create");
        drop(Store::open(&paths.database).expect("open"));
        let said = || part(&paths).lines[0].to_string();
        assert_eq!(said(), format!("Database: version {NEWEST}, as expected"));

        let file = File::options().write(true).open(&paths.database);
        let file = file.expect("open");
        let whole = file.metadata().expect("metadata").len();
        for length in [150, whole - 1] {
            file.set_len(length).expect("cut");
            let expected =
                format!("Database: version {NEWEST}, but the end of the file is missing");
            assert_eq!(said(), expected);
        }
    }

    #[test]
    fn a_database_of_another_version_is_named_with_both() {
        let newest = u32::try_from(NEWEST).expect("a small number");
        let cases = [
            (Look::Missing, "there is none yet".to_string()),
            (Look::Empty, "the file is empty".into()),
            (Look::Other, "the file isn't a database".into()),
            (
                Look::Version(newest),
                format!("version {newest}, as expected"),
            ),
            (
                Look::Version(newest + 1),
                format!(
                    "version {}, but this cruisectl expects {newest}",
                    newest + 1
                ),
            ),
        ];
        for (found, expected) in cases {
            assert_eq!(words(&found).to_string(), expected);
        }
    }
}
