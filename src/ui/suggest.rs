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

/// Whether two letters beside each other changed places, which [`distance`]
/// counts as two changes.
pub(super) fn has_swapped(typed: &str, word: &str) -> bool {
    let pairs: Vec<_> = typed.chars().zip(word.chars()).collect();
    let different = |(a, b): &(char, char)| a != b;
    let Some(at) = pairs.iter().position(different) else {
        return false;
    };
    let rest = pairs.get(at + 1..).unwrap_or_default();
    let is_swapped = |next: &(char, char)| pairs[at] == (next.1, next.0);
    typed.chars().count() == word.chars().count()
        && rest.first().is_some_and(is_swapped)
        && !rest[1..].iter().any(different)
}

/// The command that `typed` is a slip of, or `None` if it looks like a word of its own.
/// The one with the fewest slips, if there are several.
pub(super) fn meant_by<'a>(
    typed: &str,
    commands: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let typed = typed.to_lowercase();
    let slips = commands
        .into_iter()
        .filter_map(|command| Some((slips_in(&typed, command)?, command)));
    let closest = slips.min_by_key(|(count, _)| *count);
    closest.map(|(_, command)| command)
}

/// Word by word, so that a long first word doesn't excuse another second one.
fn slips_in(typed: &str, command: &str) -> Option<usize> {
    let count = |text: &str| text.split(' ').count();
    if count(typed) != count(command) {
        // Only the space is wrong, or missing.
        return slips_in_word(typed, command).filter(|slips| *slips == 1);
    }
    let words = typed.split(' ').zip(command.split(' '));
    words.map(|(typed, word)| slips_in_word(typed, word)).sum()
}

fn slips_in_word(typed: &str, word: &str) -> Option<usize> {
    if typed == word {
        return Some(0);
    }
    let (count, meant) = (typed.chars().count(), word.chars().count());
    // One slip in `no` or `ai` makes half of it another word. And somebody can paste a
    // whole page, which takes long to compare.
    if meant < 3 || count.abs_diff(meant) > 2 {
        return None;
    }
    if has_swapped(typed, word) {
        return Some(1);
    }
    let is_long = count >= 6 && meant >= 6;
    match distance(typed, word) {
        1 => Some(1),
        2 if is_long && typed.chars().next() == word.chars().next() => Some(2),
        _ => None,
    }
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
        for (typed, meant) in [
            ("BOARD", Some("board")),
            ("boar", Some("board")),
            ("bboard", Some("board")),
            ("fog", Some("log")),
            ("lgo", Some("log")),
            ("pipelne", Some("pipelines")),
            // Two changes, but another first letter or a short word.
            ("dipelne", None),
            ("bar", None),
            ("menus x", None),
            ("foo", None),
            // Half of a short name would be another one.
            ("qr", None),
            ("prs", None),
            ("x", None),
            ("", None),
            ("boards of all", None),
        ] {
            let commands = ["q", "pr", "log", "menu", "board", "pipelines"];
            assert_eq!(meant_by(typed, commands), meant, "{typed}");
        }
    }

    #[test]
    fn each_word_is_compared_by_itself() {
        let commands = ["sprint", "sprint start"];
        assert_eq!(meant_by("sprnit satrt", commands), Some("sprint start"));
        assert_eq!(meant_by("sprintstart", commands), Some("sprint start"));
        assert_eq!(meant_by("sprint stay", commands), None);
        assert_eq!(meant_by("sprint x", commands), None);
    }

    #[test]
    fn the_one_with_the_fewest_slips_is_meant() {
        assert_eq!(meant_by("merges", ["merits", "merge"]), Some("merge"));
        // Two letters swapped are one slip.
        assert_eq!(meant_by("sprnit", ["sprite", "sprint"]), Some("sprint"));
    }
}
