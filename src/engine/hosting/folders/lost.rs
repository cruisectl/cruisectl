//! What the solution of a conflict lacks of the main branch, in the words of the works.

use sha2::{Digest, Sha256};

use crate::clean::clean;
use crate::domain::work::{
    AgreedLoss, LOST_FILES, LeftOut, LostChange, LostFile, LostId, LostPlace, LostSeal, LostWhat,
};
use crate::git::{LONGEST_LINE, Missing, MissingChange, MissingLines};

pub(super) fn files(missing: &[MissingChange]) -> Vec<LostFile> {
    missing.iter().take(LOST_FILES).map(file).collect()
}

/// What the user has agreed to, and what nobody has asked them about as it is now.
pub(super) fn by_yes(
    missing: Vec<MissingChange>,
    agreed: &[AgreedLoss],
) -> (Vec<MissingChange>, Vec<MissingChange>) {
    let is_agreed = |change: &MissingChange| {
        let seal = seal(change);
        agreed.iter().any(|yes| yes.seal == seal)
    };
    missing.into_iter().partition(is_agreed)
}

/// What colleagues have to know of what the user has agreed to. Where only something else was
/// added, nothing of the main branch is left out.
pub(super) fn left_out(missing: &[MissingChange]) -> Vec<LeftOut> {
    let of_main = |change: &&MissingChange| !matches!(change.what, Missing::Besides { .. });
    let left = missing.iter().filter(of_main).map(|change| LeftOut {
        name: file(change).name,
        lines: match &change.what {
            Missing::Lines { places, more, .. } => {
                let shown = places.iter().map(|at| at.added.len() + at.removed.len());
                Some(shown.sum::<usize>() + more)
            }
            _ => None,
        },
    });
    left.collect()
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
        seal: seal(missing),
        what,
        places: places.iter().map(place).collect(),
        more,
        elsewhere: elsewhere
            .map(|spot| (clean(&spot.path.to_string_lossy()), spot.line))
            .collect(),
        is_gone: missing.id.is_none(),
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

/// With all that makes the change what it is, or a yes to it would count for something else too.
pub(super) fn seal(missing: &MissingChange) -> LostSeal {
    let LostId(id) = id(missing);
    let now = missing.id.as_deref().unwrap_or("not there");
    let mut parts = vec![id.into_bytes(), now.into()];
    for spot in &missing.moved_to {
        parts.push(spot.path.as_os_str().as_encoded_bytes().to_vec());
        parts.push(spot.line.to_string().into_bytes());
    }
    LostSeal(digest(&parts))
}

/// Without the content of the file now: an agent can change something else there, and what it
/// has said about the missing lines still holds.
fn id(missing: &MissingChange) -> LostId {
    let (what, lines) = match &missing.what {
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
    let path = missing.path.as_os_str().as_encoded_bytes();
    let parts = [path, what.as_bytes(), lines.as_bytes(), main.as_bytes()];
    LostId(digest(&parts))
}

pub(super) fn digest(parts: &[impl AsRef<[u8]>]) -> String {
    let mut all = Sha256::new();
    for part in parts.iter().map(AsRef::as_ref) {
        all.update(part.len().to_le_bytes());
        all.update(part);
    }
    let bytes = all.finalize();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_gone_of_the_main_branch_counts_as_left_out() {
        let places = vec![MissingLines {
            added: vec!["theirs".into()],
            removed: vec!["ours".into(), "old".into()],
            ..MissingLines::default()
        }];
        let digest = String::new();
        let change = |name: &str, what| MissingChange {
            path: name.into(),
            id: None,
            main: None,
            what,
            moved_to: Vec::new(),
        };
        let lines = Missing::Lines {
            places: places.clone(),
            more: 4,
            digest: digest.clone(),
        };
        let more = 0;
        let besides = Missing::Besides {
            places,
            more,
            digest,
        };
        let all = [
            change("a.rs", lines),
            change("b.rs", besides),
            change("c.png", Missing::Content),
        ];

        let left_out = left_out(&all);

        let left_out = left_out.iter().map(|file| (file.name.as_str(), file.lines));
        let expected = [("a.rs", Some(7)), ("c.png", None)];
        assert_eq!(left_out.collect::<Vec<_>>(), expected);
    }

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
