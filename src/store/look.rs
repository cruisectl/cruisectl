//! Finds out the version of a database without opening it.
//!
//! So nothing waits for a lock, no file changes, and it also works if the database is
//! damaged. <https://sqlite.org/fileformat2.html> has the places of the numbers.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::os::unix::fs::FileExt;
use std::path::Path;

use super::{MIGRATIONS, suffixed};

/// The version that this program makes.
pub(crate) const NEWEST: usize = MIGRATIONS.len();

const MAGIC: &[u8] = b"SQLite format 3\0";
const HEADER: usize = 100;
/// Where `PRAGMA user_version` is.
const VERSION_AT: usize = 60;
/// The last bit says in which order the checksums are.
const WAL_MAGIC: u32 = 0x377f_0682;
const WAL_HEADER: usize = 32;
/// In front of each page there.
const PART_HEADER: usize = 24;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Missing,
    /// Without a single byte.
    Empty,
    /// The file isn't a database.
    Other,
    Version(u32),
}

pub(crate) fn look(database: &Path) -> io::Result<Look> {
    // First what is beside it: from there it moves into the file.
    let newer = version_beside(database)?;
    let file = match File::open(database) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Look::Missing),
        file => file?,
    };
    let mut start = [0; HEADER];
    let length = file.read_at(&mut start, 0)?;
    Ok(match newer.or(version_in(&start)) {
        _ if length == 0 => Look::Empty,
        Some(version) if length == HEADER => Look::Version(version),
        _ => Look::Other,
    })
}

/// Reads it in the first page of a database.
fn version_in(page: &[u8; HEADER]) -> Option<u32> {
    page.starts_with(MAGIC).then(|| number(page, VERSION_AT))
}

/// The last version in the file for changes that aren't in the database yet. As in
/// `SQLite`, a change counts once its end is there, and only until the first part that
/// is left over from before.
fn version_beside(database: &Path) -> io::Result<Option<u32>> {
    let file = match File::open(suffixed(database, "-wal")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let mut head = [0; WAL_HEADER];
    let length = file.metadata()?.len();
    if file.read_at(&mut head, 0)? < WAL_HEADER || number(&head, 0) & !1 != WAL_MAGIC {
        return Ok(None);
    }
    let page_size = u64::from(number(&head, 8));
    let salts = &head[16..24];
    let (mut found, mut unfinished) = (None, None);
    let mut at = WAL_HEADER as u64;
    let mut part = [0; PART_HEADER + HEADER];
    // Each step goes on by a page, and the smallest page has 512 bytes.
    while page_size >= 512 && at + PART_HEADER as u64 + page_size <= length {
        file.read_exact_at(&mut part, at)?;
        let (about, page) = part.split_at(PART_HEADER);
        if about[8..16] != *salts {
            break;
        }
        if number(about, 0) == 1 {
            unfinished = page.first_chunk().and_then(version_in);
        }
        // How many pages there are now, which is only said at the end of a change.
        if number(about, 4) != 0 {
            found = unfinished.or(found);
        }
        at += PART_HEADER as u64 + page_size;
    }
    Ok(found)
}

fn number(bytes: &[u8], at: usize) -> u32 {
    let four = bytes[at..].first_chunk().copied().unwrap_or_default();
    u32::from_be_bytes(four)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;
    use crate::store::Store;

    fn newest() -> Look {
        Look::Version(u32::try_from(NEWEST).expect("a small number"))
    }

    #[test]
    fn the_version_is_found_while_the_database_is_in_use_and_later() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.db");
        assert_eq!(look(&file).expect("look"), Look::Missing);

        let store = Store::open(&file).expect("open");
        assert_eq!(look(&file).expect("look"), newest());

        drop(store);
        assert_eq!(look(&file).expect("look"), newest());
    }

    /// As with a new version that has just changed it.
    #[test]
    fn a_version_that_is_not_in_the_file_itself_yet_counts() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.db");
        drop(Store::open(&file).expect("open"));
        let conn = rusqlite::Connection::open(&file).expect("open");
        conn.pragma_update(None, "user_version", 77)
            .expect("change");

        assert_eq!(look(&file).expect("look"), Look::Version(77));
    }

    /// As after a crash while it was written.
    #[test]
    fn a_change_without_its_end_does_not_count() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.db");
        let conn = rusqlite::Connection::open(&file).expect("open");
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA user_version = 5;
            BEGIN; PRAGMA user_version = 6; CREATE TABLE more (text TEXT); COMMIT;",
        )
        .expect("change");
        assert_eq!(look(&file).expect("look"), Look::Version(6));

        let copy = folder.path().join("b.db");
        fs::copy(&file, &copy).expect("copy");
        let beside = fs::read(suffixed(&file, "-wal")).expect("read");
        fs::write(suffixed(&copy, "-wal"), &beside[..beside.len() - 1]).expect("write");

        assert_eq!(look(&copy).expect("look"), Look::Version(5));

        // What doesn't begin like such a file isn't one.
        fs::write(suffixed(&copy, "-wal"), [&[0], &beside[1..]].concat()).expect("write");
        assert_eq!(look(&copy).expect("look"), Look::Version(0));
    }

    /// `SQLite` writes over the start of what is beside the database, and the rest stays.
    #[test]
    fn what_is_left_over_from_before_does_not_count() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.db");
        let conn = rusqlite::Connection::open(&file).expect("open");
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA user_version = 5; PRAGMA user_version = 6;
            PRAGMA wal_checkpoint(RESTART); PRAGMA user_version = 7;",
        )
        .expect("change");

        assert_eq!(look(&file).expect("look"), Look::Version(7));
    }

    #[test]
    fn other_files_are_no_database() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.db");
        let cases: [(&[u8], Look); 4] = [
            (b"", Look::Empty),
            (b"short", Look::Other),
            (&[7; 200], Look::Other),
            (b"SQLite format 3\0", Look::Other),
        ];
        for (bytes, expected) in cases {
            fs::write(&file, bytes).expect("write");
            assert_eq!(look(&file).expect("look"), expected);
        }
        look(folder.path()).expect_err("a folder");
    }

    #[test]
    fn a_damaged_file_beside_it_changes_nothing() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.db");
        drop(Store::open(&file).expect("open"));
        for bytes in [vec![0; 10], vec![0; 9000], vec![255; 9000]] {
            fs::write(suffixed(&file, "-wal"), bytes).expect("write");
            assert_eq!(look(&file).expect("look"), newest());
        }
    }
}
