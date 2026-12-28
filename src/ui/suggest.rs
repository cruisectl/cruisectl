//! "Did you mean" for misspelled settings and commands.

/// The candidate that needs the fewest changes to become `word`; the first one
/// wins a tie. Empty without candidates.
pub(super) fn closest<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> &'a str {
    candidates
        .into_iter()
        .min_by_key(|candidate| distance(word, candidate))
        .unwrap_or_default()
}

/// Levenshtein distance, computed one row at a time.
pub(super) fn distance(a: &str, b: &str) -> usize {
    let first: Vec<usize> = (0..=b.chars().count()).collect();
    let last = a.chars().enumerate().fold(first, |above, (i, from)| {
        b.chars().enumerate().fold(vec![i + 1], |mut row, (j, to)| {
            let replace = above[j] + usize::from(from != to);
            row.push(replace.min(above[j + 1] + 1).min(row[j] + 1));
            row
        })
    });
    last[last.len() - 1]
}

/// The candidate that `wrong` is a slip of: capital letters, one change, two letters
/// swapped, or two changes in a longer word. The closest one, if there are several.
pub(super) fn meant_by<'a>(
    wrong: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let wrong = wrong.to_lowercase();
    let length = |text: &str| text.chars().count();
    let letters = |text: &str| {
        let mut letters: Vec<_> = text.chars().collect();
        letters.sort_unstable();
        letters
    };
    let changes = |candidate: &str| {
        let (typed, meant) = (length(&wrong), length(candidate));
        // Somebody can paste a whole page, and that takes long to compare.
        if typed.abs_diff(meant) > 2 {
            return None;
        }
        let changes = distance(&wrong, candidate);
        let is_slip = match changes {
            0 => true,
            // Of a single letter, nothing would be left.
            1 => typed > 1 && meant > 1,
            2 => (typed >= 4 && meant >= 4) || letters(&wrong) == letters(candidate),
            _ => false,
        };
        is_slip.then_some(changes)
    };
    let slips = candidates
        .into_iter()
        .filter_map(|candidate| Some((changes(candidate)?, candidate)));
    let closest = slips.min_by_key(|(changes, _)| *changes);
    closest.map(|(_, candidate)| candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_counts_changes() {
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("abc", ""), 3);
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(distance("esc", "esc"), 0);
    }

    #[test]
    fn the_closest_candidate_wins() {
        assert_eq!(closest("boar", ["log", "board"]), "board");
        assert_eq!(closest("x", []), "");
    }

    #[test]
    fn a_slip_is_one_change_or_two_in_a_longer_word() {
        for (wrong, meant) in [
            ("boar", Some("board")),
            ("BOARD", Some("board")),
            ("pipelne", Some("pipelines")),
            ("lgo", Some("log")),
            ("fog", Some("log")),
            ("foo", None),
            ("x", None),
            ("", None),
            ("boards of all", None),
        ] {
            assert_eq!(
                meant_by(wrong, ["q", "log", "board", "pipelines"]),
                meant,
                "{wrong}"
            );
        }
    }

    #[test]
    fn the_closest_of_several_is_meant() {
        assert_eq!(meant_by("prnt", ["sprint", "print"]), Some("print"));
    }
}
