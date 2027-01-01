//! Places in code, without the folders of the user.

use std::fmt;

/// Stands for code that is neither ours nor of a library.
const ELSEWHERE: &str = "a place outside of cruisectl";

/// A file and a line in our code or in that of a library. Libraries are in the home
/// folder, so their paths begin with its name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place(String);

impl Place {
    /// Reads a place as Rust writes it: `src/a.rs:7`, perhaps with a column. `None` if
    /// this is something else.
    pub fn read(text: &str) -> Option<Self> {
        let (file, numbers) = text.rsplit_once(".rs:")?;
        let line = numbers.split(':').next()?;
        let is_number = |text: &str| text.parse::<u32>().is_ok();
        if !numbers.split(':').all(is_number) {
            return None;
        }
        let is_path = file.starts_with('/') || !file.contains(char::is_whitespace);
        let short = short(file);
        let place = short.map(|file| format!("{file}.rs:{line}"));
        is_path.then(|| Self(place.unwrap_or_else(|| ELSEWHERE.into())))
    }

    /// Reads one that was kept as it is shown. `None` if this is something else.
    pub fn read_short(text: &str) -> Option<Self> {
        if text == ELSEWHERE {
            return Some(Self(text.into()));
        }
        let (file, line) = text.rsplit_once(".rs:")?;
        let is_place = is_short(file) && line.parse::<u32>().is_ok();
        is_place.then(|| Self(text.into()))
    }

    /// Whether it is in this file of ours.
    pub fn is_in(&self, file: &str) -> bool {
        self.0
            .strip_prefix(file)
            .is_some_and(|line| line.starts_with(':'))
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The part of a path that is the same for everybody.
fn short(file: &str) -> Option<&str> {
    let after = |folder: &str| {
        // The last one, since the folder of the user could have the same name.
        let (_, rest) = file.rsplit_once(folder)?;
        // What comes next is a mark of the registry or of the compiler.
        rest.split_once('/').map(|(_, rest)| rest)
    };
    let short = if is_ours(file) {
        // A crate of ours can have its files in `src`: `crates/part/../../src/a.rs`.
        file.rsplit_once("/../").map_or(file, |(_, rest)| rest)
    } else {
        let library = after("/registry/src/").map(|file| in_our_package(file).unwrap_or(file));
        library.or_else(|| after("/rustc/"))?
    };
    is_short(short).then_some(short)
}

/// Whether [`short`] can have made this: a path in our code, in that of Rust or in a
/// package with its version.
fn is_short(file: &str) -> bool {
    let has_version = file.split_once('/').is_some_and(|(folder, _)| {
        let mut parts = folder.match_indices('-');
        parts.any(|(at, _)| at > 0 && is_version(&folder[at + 1..]))
    });
    (is_ours(file) || file.starts_with("library/") || has_version) && has_usual_signs(file)
}

fn is_ours(file: &str) -> bool {
    let folders = ["src/", "tests/", "crates/"];
    folders.iter().any(|folder| file.starts_with(folder))
}

fn has_usual_signs(file: &str) -> bool {
    let is_usual = |c: char| c.is_ascii_alphanumeric() || "_-+./".contains(c);
    file.chars().all(is_usual) && !file.contains("..")
}

/// The path inside our own package. Cargo builds it like a library if it comes from a
/// registry. The log can have lines of other versions, so any version counts.
fn in_our_package(file: &str) -> Option<&str> {
    let (package, path) = file.split_once('/')?;
    // Not the name of the crate that this file is in, which is only a part of the package.
    let version = package.strip_prefix("cruisectl-")?;
    // The name of another package can go on with a number too, as in `name-2-1.0.0`.
    is_version(version).then_some(path)
}

fn is_version(text: &str) -> bool {
    let mut numbers = text.splitn(3, '.');
    let mut is_number = || {
        numbers
            .next()
            .is_some_and(|part| part.parse::<u64>().is_ok())
    };
    is_number() && is_number()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<String> {
        Place::read(text).map(|place| place.to_string())
    }

    #[test]
    fn places_lose_the_folder_of_the_user() {
        let cases = [
            ("src/engine/sync.rs:81", "src/engine/sync.rs:81"),
            ("src/engine/sync.rs:81:9", "src/engine/sync.rs:81"),
            ("crates/part/src/scan.rs:7:5", "crates/part/src/scan.rs:7"),
            (
                "crates/part/../../src/part/scan.rs:7:5",
                "src/part/scan.rs:7",
            ),
            (
                "/home/alex/.cargo/registry/src/index.crates.io-1949cf/reqwest-0.13.1/src/a_b.rs:5",
                "reqwest-0.13.1/src/a_b.rs:5",
            ),
            (
                "/home/Alex Doe/.cargo/registry/src/index/c-1.0.0+4/src/lib.rs:5",
                "c-1.0.0+4/src/lib.rs:5",
            ),
            (
                "/home/a/registry/src/secret/.cargo/registry/src/index/c-1.0.0/src/lib.rs:5",
                "c-1.0.0/src/lib.rs:5",
            ),
            (
                "/home/alex/.cargo/registry/src/index/cruisectl-0.1.0/src/engine/sync.rs:81",
                "src/engine/sync.rs:81",
            ),
            (
                "/home/alex/.cargo/registry/src/index/cruisectl-more-0.1.0/src/engine/sync.rs:81",
                "cruisectl-more-0.1.0/src/engine/sync.rs:81",
            ),
            (
                "/home/alex/.cargo/registry/src/index/cruisectl-2-1.0.0/src/engine/sync.rs:81",
                "cruisectl-2-1.0.0/src/engine/sync.rs:81",
            ),
            (
                "/home/alex/.cargo/registry/src/index/other-0.1.0/src/engine/sync.rs:81",
                "other-0.1.0/src/engine/sync.rs:81",
            ),
            (
                "/rustc/0a1b2c/library/core/src/option.rs:7:1",
                "library/core/src/option.rs:7",
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(read(text).as_deref(), Some(expected), "{text}");
        }
    }

    #[test]
    fn other_places_say_nothing() {
        for text in [
            "/home/alex/work/secret/src/lib.rs:5",
            "/home/alex/registry/src/lib.rs:5",
            "secret/lib.rs:5",
            "src/../secret.rs:5",
            "src/a,secret.rs:5",
            "/rustc/0a1b2c/secret/lib.rs:5",
            "/x/registry/src/index/secret/lib.rs:5",
            "/x/registry/src/index/a-1/se cret.rs:5",
        ] {
            assert_eq!(read(text).as_deref(), Some(ELSEWHERE), "{text}");
        }
    }

    /// Anybody could have written the file that they are read from.
    #[test]
    fn only_a_place_that_could_have_been_kept_is_read_again() {
        let read = |text: &str| Place::read_short(text).map(|place| place.to_string());
        for text in [
            "src/engine/sync.rs:81",
            "tests/binary/crash.rs:5",
            "crates/part/src/scan.rs:7",
            "library/core/src/option.rs:7",
            "c-1.0.0+4/src/lib.rs:5",
            "a-b-1.0.0-rc.1/build.rs:5",
            ELSEWHERE,
        ] {
            assert_eq!(read(text).as_deref(), Some(text));
        }
        for text in [
            "alex.doe/secret-project.rs:5",
            "secret-1/lib.rs:5",
            "-1.0.0/lib.rs:5",
            "secret.rs:5",
            "/src/a.rs:5",
            "src/a.rs:5:9",
            "src/a.rs",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn a_text_is_no_place() {
        for text in [
            "",
            "src/a.rs",
            "src/a.rs:",
            "src/a.rs:x",
            "src/a.rs:5:secret",
            "could not read src/a.rs:5",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
