//! Names in a row, as a sentence has them.

use std::borrow::Borrow;

/// Such as `a, b and c`. Empty without any.
pub fn listed<T: Borrow<str>>(names: &[T]) -> String {
    in_a_row(names, "and")
}

/// Such as `a, b or c`. Empty without any.
pub fn either<T: Borrow<str>>(names: &[T]) -> String {
    in_a_row(names, "or")
}

fn in_a_row<T: Borrow<str>>(names: &[T], word: &str) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => {
            format!("{} {word} {}", first.join(", "), last.borrow())
        }
        _ => names.concat(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_name_has_a_word_before_it() {
        for (names, all, one) in [
            (&[][..], "", ""),
            (&["a"], "a", "a"),
            (&["a", "b"], "a and b", "a or b"),
            (&["a", "b", "c"], "a, b and c", "a, b or c"),
        ] {
            assert_eq!(listed(names), all);
            assert_eq!(either(names), one);
        }
    }
}
