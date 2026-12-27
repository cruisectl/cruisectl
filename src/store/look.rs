//! Finds out the version of a database without opening it.
//!
//! So nothing waits for a lock, no file changes, and it also works if the database is
//! damaged. <https://sqlite.org/fileformat2.html> has the places of the numbers.

use std::fs::File;
use std::io::{self, BufReader, ErrorKind, Read};
use std::os::unix::fs::FileExt;
use std::path::Path;

use super::{MIGRATIONS, suffixed};

/// The version that this program makes.
pub(crate) const NEWEST: usize = MIGRATIONS.len();

const MAGIC: &[u8] = b"SQLite format 3\0";
const HEADER: usize = 100;
/// Where `PRAGMA user_version` is.
const VERSION_AT: usize = 60;
/// The last bit says in which order the sums read their numbers.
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
    /// The same, but the file is shorter than it says itself.
    CutOff(u32),
}

pub(crate) fn look(database: &Path) -> io::Result<Look> {
    // First what is beside it: from there it moves into the file.
    let newer = version_beside(database)?;
    let file = match File::open(database) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Look::Missing),
        file => file?,
    };
    let mut start = [0; HEADER];
    let read = file.read_at(&mut start, 0)?;
    let length = file.metadata()?.len();
    Ok(match (newer, version_in(&start)) {
        _ if read == 0 => Look::Empty,
        (_, None) => Look::Other,
        _ if read < HEADER => Look::Other,
        // With a newer one beside it, the rest of the file may still be on its way.
        (None, Some(version)) if length < whole_length(&start) => Look::CutOff(version),
        (Some(version), _) | (None, Some(version)) => Look::Version(version),
    })
}

/// How long the file has to be, or 0 if it doesn't say so. The number of pages only
/// counts if whoever wrote it last knew it.
fn whole_length(start: &[u8; HEADER]) -> u64 {
    let is_known = number(start, 24) == number(start, 92);
    let page_size = match u16::from_be_bytes([start[16], start[17]]) {
        1 => 65_536,
        size => u64::from(size),
    };
    if is_known {
        page_size * u64::from(number(start, 28))
    } else {
        0
    }
}

/// Reads it in the first page of a database.
fn version_in(page: &[u8; HEADER]) -> Option<u32> {
    page.starts_with(MAGIC).then(|| number(page, VERSION_AT))
}

/// The last version in the file for changes that aren't in the database yet. As in
/// `SQLite`, a change counts once its end is there, and only until the first part that
/// is left over from before or has a wrong sum.
fn version_beside(database: &Path) -> io::Result<Option<u32>> {
    let file = match File::open(suffixed(database, "-wal")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    let length = file.metadata()?.len();
    let mut file = BufReader::new(file);
    let mut head = [0; WAL_HEADER];
    if length < WAL_HEADER as u64 {
        return Ok(None);
    }
    file.read_exact(&mut head)?;
    let mut sums = Sums::new(number(&head, 0) & 1 == 1);
    sums.add(&head[..24]);
    if number(&head, 0) & !1 != WAL_MAGIC || !sums.are(&head[24..]) {
        return Ok(None);
    }
    let page_size = number(&head, 8) as usize;
    let salts = &head[16..24];
    let (mut found, mut unfinished) = (None, None);
    let parts = (length - WAL_HEADER as u64) / (PART_HEADER + page_size) as u64;
    for _ in 0..parts {
        let mut about = [0; PART_HEADER];
        file.read_exact(&mut about)?;
        let mut page = vec![0; page_size];
        file.read_exact(&mut page)?;
        sums.add(&about[..8]);
        sums.add(&page);
        if about[8..16] != *salts || !sums.are(&about[16..]) {
            break;
        }
        if number(&about, 0) == 1 {
            unfinished = page.first_chunk().and_then(version_in);
        }
        // How many pages there are now, which is only said at the end of a change.
        if number(&about, 4) != 0 {
            found = unfinished.or(found);
        }
    }
    Ok(found)
}

/// The two sums of `SQLite` over everything up to a place.
struct Sums {
    are_big_endian: bool,
    first: u32,
    second: u32,
}

impl Sums {
    fn new(are_big_endian: bool) -> Self {
        Self {
            are_big_endian,
            first: 0,
            second: 0,
        }
    }

    fn add(&mut self, bytes: &[u8]) {
        let read = if self.are_big_endian {
            u32::from_be_bytes
        } else {
            u32::from_le_bytes
        };
        for pair in bytes.as_chunks::<4>().0.as_chunks::<2>().0 {
            let (one, two) = (read(pair[0]), read(pair[1]));
            self.first = self.first.wrapping_add(one).wrapping_add(self.second);
            self.second = self.second.wrapping_add(two).wrapping_add(self.first);
        }
    }

    /// Whether these are the same. They are written with the big end first.
    fn are(&self, written: &[u8]) -> bool {
        number(written, 0) == self.first && number(written, 4) == self.second
    }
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

    /// As after a crash or on a full disk. `SQLite` leaves these out as well.
    #[test]
    fn a_change_with_a_wrong_sum_does_not_count() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.db");
        let conn = rusqlite::Connection::open(&file).expect("open");
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA user_version = 5;
            PRAGMA wal_checkpoint(TRUNCATE); PRAGMA user_version = 6;",
        )
        .expect("change");
        let copy = folder.path().join("b.db");
        fs::copy(&file, &copy).expect("copy");
        let beside = fs::read(suffixed(&file, "-wal")).expect("read");
        let look_with = |bytes: &[u8]| {
            fs::write(suffixed(&copy, "-wal"), bytes).expect("write");
            look(&copy).expect("look")
        };
        assert_eq!(look_with(&beside), Look::Version(6));

        // In the sums of the start and of the part, in the version and in the page.
        for at in [24, 28, 32 + 16, 32 + 20, 32 + 24 + 60, beside.len() - 1] {
            let mut damaged = beside.clone();
            damaged[at] ^= 1;
            assert_eq!(look_with(&damaged), Look::Version(5), "{at}");
        }
    }

    /// Only another kind of computer writes them like this.
    #[test]
    fn sums_can_have_the_big_end_first() {
        let bytes = [0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4];
        let mut sums = Sums::new(true);
        sums.add(&bytes);
        assert!(sums.are(&[0, 0, 0, 7, 0, 0, 0, 14]));
        sums = Sums::new(false);
        sums.add(&bytes);
        assert!(sums.are(&[7, 0, 0, 0, 14, 0, 0, 0]));
    }

    #[test]
    fn a_file_is_only_cut_off_if_it_says_how_long_it_is() {
        let mut start = [0; HEADER];
        start[16..18].copy_from_slice(&[16, 0]);
        start[31] = 3;
        assert_eq!(whole_length(&start), 3 * 4096);
        start[16..18].copy_from_slice(&[0, 1]);
        assert_eq!(whole_length(&start), 3 * 65_536);
        // Somebody has changed it since who didn't know the number.
        start[27] = 1;
        assert_eq!(whole_length(&start), 0);
    }

    /// As in the middle of moving the changes into the file.
    #[test]
    fn a_short_file_with_all_changes_beside_it_is_whole() {
        let folder = TempDir::new().expect("temp dir");
        let file = folder.path().join("a.db");
        let conn = rusqlite::Connection::open(&file).expect("open");
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; CREATE TABLE one (text TEXT);
            PRAGMA wal_checkpoint(TRUNCATE); PRAGMA user_version = 6;",
        )
        .expect("change");
        let short = File::options().write(true).open(&file).expect("open");
        short.set_len(4096).expect("cut");

        assert_eq!(look(&file).expect("look"), Look::Version(6));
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
