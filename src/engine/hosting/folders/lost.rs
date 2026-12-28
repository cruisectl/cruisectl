//! What the solution of a conflict lacks of the main branch, in the words of the works.

use sha2::{Digest, Sha256};

use crate::clean::clean;
use crate::domain::work::{LOST_FILES, LostChange, LostFile, LostId, LostPlace, LostWhat};
use crate::git::{LONGEST_LINE, Missing, MissingChange, MissingLines};

pub(super) fn files(missing: &[MissingChange]) -> Vec<LostFile> {
    missing.iter().take(LOST_FILES).map(file).collect()
}

pub(super) fn changes(missing: &[MissingChange]) -> Vec<LostChange> {
    missing.iter().take(LOST_FILES).map(change).collect()
}

fn change(missing: &MissingChange) -> LostChange {
    let (what, places, more) = match &missing.what {
        Missing::Lines { places, more, .. } => (LostWhat::Lines, &places[..], *more),
        Missing::Besides { places, more, .. } => (LostWhat::Besides, &places[..], *more),
        Missing::Deletion => (LostWhat::Deletion, &[][..], 0),
        Missing::LineEnds => (LostWhat::LineEnds, &[][..], 0),
        Missing::Kind => (LostWhat::Kind, &[][..], 0),
        Missing::Content => (LostWhat::Content, &[][..], 0),
        Missing::TooLong => (LostWhat::TooLong, &[][..], 0),
    };
    let elsewhere = missing.moved_to.iter();
    LostChange {
        file: file(missing),
        what,
        places: places.iter().map(place).collect(),
        more,
        elsewhere: elsewhere
            .map(|spot| (clean(&spot.path.to_string_lossy()), spot.line))
            .collect(),
    }
}

fn place(lines: &MissingLines) -> LostPlace {
    LostPlace {
        line: lines.line,
        was_in_conflict: lines.was_in_conflict,
        missing: lines.added.iter().map(|line| whole_words(line)).collect(),
        still_there: lines.removed.iter().map(|line| whole_words(line)).collect(),
    }
}

/// An agent gets these lines, and logins are blanked in them later. Half of one would stay.
fn whole_words(line: &str) -> String {
    let start = line.strip_suffix('…');
    let start = start.filter(|_| line.chars().count() == LONGEST_LINE);
    let Some(start) = start else {
        return line.to_owned();
    };
    let end = start.trim_end_matches(|char: char| !char.is_whitespace());
    format!("{end}…")
}

fn file(missing: &MissingChange) -> LostFile {
    LostFile {
        id: id(missing),
        name: clean(&missing.path.to_string_lossy()),
    }
}

/// Without the content of the file now: an agent can change something else there, and what it
/// has said about the missing lines still holds.
fn id(missing: &MissingChange) -> LostId {
    let (what, digest) = match &missing.what {
        Missing::Lines { digest, .. } => ("lines", digest.as_str()),
        Missing::Besides { digest, .. } => ("besides", digest.as_str()),
        Missing::Deletion => ("deletion", ""),
        Missing::LineEnds => ("ends", ""),
        Missing::Kind => ("kind", ""),
        Missing::Content => ("content", ""),
        Missing::TooLong => ("too long", ""),
    };
    let main = missing.main.as_ref();
    let main = main.map(|main| format!("{} {}", main.kind, main.id));
    let main = main.unwrap_or_default();
    let mut all = Sha256::new();
    let path = missing.path.as_os_str().as_encoded_bytes();
    for part in [path, what.as_bytes(), digest.as_bytes(), main.as_bytes()] {
        all.update(part.len().to_le_bytes());
        all.update(part);
    }
    let bytes = all.finalize();
    LostId(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_half_of_a_login_is_left_at_the_end_of_a_long_line() {
        let start = "let token = ";
        let cut = |text: &str| crate::clean::cut_to(text, LONGEST_LINE);
        let secret = "ghp_".to_owned() + &"0".repeat(300);
        assert_eq!(
            whole_words(&cut(&format!("{start}{secret}"))),
            "let token = …"
        );
        assert_eq!(whole_words(&cut(&secret)), "…");
        for whole in ["let short = 1;", "// and so on…"] {
            assert_eq!(whole_words(&cut(whole)), whole);
        }
    }
}
