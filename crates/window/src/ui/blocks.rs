//! Where `{` and `}` lead.

/// The next of these places, which are in their order, or else the last one there is.
pub fn next_start(starts: &[usize], at: usize, last: usize) -> usize {
    let next = starts.iter().find(|start| **start > at);
    next.copied().unwrap_or(last)
}

/// The one before, or else the very first place.
pub fn previous_start(starts: &[usize], at: usize) -> usize {
    let before = starts.iter().rfind(|start| **start < at);
    before.copied().unwrap_or(0)
}

/// The empty row behind the paragraph, or else the last row, as in Vim.
pub fn paragraph_end(is_empty: impl Fn(usize) -> bool, at: usize, last: usize) -> usize {
    let mut was_in_text = false;
    for row in at..=last {
        if !is_empty(row) {
            was_in_text = true;
        } else if was_in_text {
            return row;
        }
    }
    last
}

/// The empty row before the paragraph, if there is one.
pub fn paragraph_start(is_empty: impl Fn(usize) -> bool, at: usize) -> Option<usize> {
    let mut was_in_text = false;
    for row in (0..=at).rev() {
        if !is_empty(row) {
            was_in_text = true;
        } else if was_in_text {
            return Some(row);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_are_left_at_the_empty_rows_around_them() {
        let rows = ["", "a", "b", "", "", "c", "", "d"];
        let is_empty = |row: usize| rows[row].is_empty();

        let ends = (0..8).map(|at| paragraph_end(is_empty, at, 7));
        assert_eq!(ends.collect::<Vec<_>>(), [3, 3, 3, 6, 6, 6, 7, 7]);
        let starts = (0..8).map(|at| paragraph_start(is_empty, at));
        let expected = [
            None,
            Some(0),
            Some(0),
            Some(0),
            Some(0),
            Some(4),
            Some(4),
            Some(6),
        ];
        assert_eq!(starts.collect::<Vec<_>>(), expected);
        assert_eq!(paragraph_start(|_| false, 3), None);
    }

    #[test]
    fn beyond_the_last_group_there_is_only_the_end() {
        let starts = [2, 5];
        let next = [0, 2, 5, 9].map(|at| next_start(&starts, at, 9));
        assert_eq!(next, [2, 5, 9, 9]);
        let before = [0, 2, 3, 5, 9].map(|at| previous_start(&starts, at));
        assert_eq!(before, [0, 0, 2, 2, 5]);
    }
}
