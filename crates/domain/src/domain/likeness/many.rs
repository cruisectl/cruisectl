//! What [`Likeness`](super::Likeness) says, but fast enough to compare hundreds of texts with each
//! other. Of long ones it only knows the words, and not the letters. Short ones are similar here
//! if they are there, but the score can be lower: letters count only if they are enough to make
//! two similar.

use strsim::normalized_damerau_levenshtein;

use super::{
    LEAST_CHARACTERS, SIMILAR_LETTERS, SIMILAR_WORDS, Word, has_same_words, shared_words, words,
};

/// In characters. The time for the letters grows with the square of it, and two long texts that
/// are alike have words in common.
const LONGEST_BY_LETTERS: usize = 40;
/// In characters. Two related words that are longer than this begin with the same ones.
const START: usize = 3;

/// A text with all that needs to be found out only once.
pub struct OneOfMany<'a> {
    text: &'a str,
    words: Vec<Word<'a>>,
    /// The beginnings of the words, sorted.
    starts: Vec<Start>,
    /// Sorted. `None` if the text is too long for them.
    letters: Option<Vec<char>>,
}

type Start = [Option<char>; START];

impl<'a> OneOfMany<'a> {
    /// `text` comes from [`tidy`](super::tidy).
    pub fn of(text: &'a str) -> Self {
        let words = words(text);
        let start = |word: &Word| {
            let mut signs = word.text.chars();
            std::array::from_fn(|_| signs.next())
        };
        let mut starts: Vec<Start> = words.iter().map(start).collect();
        starts.sort_unstable();
        let mut letters: Vec<char> = text.chars().collect();
        letters.sort_unstable();
        let is_short = letters.len() <= LONGEST_BY_LETTERS;
        Self {
            text,
            words,
            starts,
            letters: is_short.then_some(letters),
        }
    }

    /// How much two similar ones have in common, from 0 to 1, or `None` if they aren't similar.
    pub fn likeness(&self, other: &Self) -> Option<f64> {
        if self.text == other.text {
            return Some(1.0);
        }
        if self.says_too_little() || other.says_too_little() {
            return None;
        }
        let (by_words, is_same) = self.by_words(other).unwrap_or_default();
        if is_same {
            return Some(1.0);
        }
        let by_letters = self.by_letters(other).unwrap_or_default();
        let is_similar = by_words >= SIMILAR_WORDS || by_letters >= SIMILAR_LETTERS;
        is_similar.then(|| by_words.max(by_letters))
    }

    fn says_too_little(&self) -> bool {
        self.text.chars().nth(LEAST_CHARACTERS - 1).is_none()
    }

    /// Also whether they are the same words. `None` if so few of them begin in the same way that
    /// they can't be similar.
    fn by_words(&self, other: &Self) -> Option<(f64, bool)> {
        let all = count(self.starts.len() + other.starts.len());
        let most = 2.0 * count(shared(&self.starts, &other.starts)) / all;
        let is_same = || has_same_words(&self.words, &other.words);
        (most >= SIMILAR_WORDS).then(|| (shared_words(&self.words, &other.words), is_same()))
    }

    /// `None` if one is too long, or if so few letters are the same that they can't be similar.
    fn by_letters(&self, other: &Self) -> Option<f64> {
        let (letters, others) = (self.letters.as_ref()?, other.letters.as_ref()?);
        let longest = count(letters.len().max(others.len()));
        let most = count(shared(letters, others)) / longest;
        (most >= SIMILAR_LETTERS).then(|| normalized_damerau_levenshtein(self.text, other.text))
    }
}

/// How many of two sorted lists have a partner of their own in the other.
fn shared<T: Ord>(one: &[T], other: &[T]) -> usize {
    let mut others = other.iter().peekable();
    let has_partner = |it: &&T| {
        while others.next_if(|other| other < it).is_some() {}
        others.next_if_eq(it).is_some()
    };
    one.iter().filter(has_partner).count()
}

#[expect(clippy::cast_precision_loss, reason = "texts are short")]
fn count(number: usize) -> f64 {
    number as f64
}

#[cfg(test)]
mod tests {
    use super::super::{Likeness, tidy};
    use super::*;

    const SHORT: [&str; 16] = [
        "Flickers",
        "Flickrs",
        "The menu flickers",
        "A menu flickers",
        "Menus flicker in the UI",
        "UI of the menu",
        "Re-fund but-ton ignores th-emes",
        "Refund button ignores themes",
        "Ignored themes: refund button",
        "Rechnung wird gerundet",
        "Rechnugn wrid gerudnet",
        "Support for C++",
        "Support for C#",
        "Pay by invoice",
        "Allow payment by invoice",
        "退款金额被四舍五入到整数法郎",
    ];
    const LONG: [&str; 6] = [
        "The refund of an order rounds to whole francs, so customers get too little back",
        "Customers get too little back, since refunds of orders are rounded to whole francs",
        "This function does not check whether the token of the session has expired by now",
        "This function does not check whether the folder of the story is there, and fails",
        "The session goes on although its token has expired, since the function checks nothing",
        "Dead code after the loop in the reader of the settings, which nobody calls any more",
    ];

    fn likeness(one: &str, other: &str) -> Option<f64> {
        let [one, other] = [one, other].map(tidy);
        OneOfMany::of(&one).likeness(&OneOfMany::of(&other))
    }

    /// Nothing that saves time may lose a pair.
    #[test]
    fn short_texts_are_as_alike_as_one_by_one() {
        let mut similar = 0;
        for one in SHORT {
            for other in SHORT {
                let expected = Likeness::of(one, other);
                let score = if expected.is_same() {
                    1.0
                } else {
                    expected.score()
                };
                let expected = expected.is_similar().then_some(score);
                assert_eq!(likeness(one, other), expected, "{one} / {other}");
                similar += usize::from(expected.is_some());
            }
        }
        assert!(similar > SHORT.len() + 10, "{similar}");
    }

    #[test]
    fn long_texts_are_as_alike_as_their_words() {
        let mut similar = 0;
        for one in LONG {
            for other in LONG {
                let expected = Likeness::of(one, other).by_words;
                let expected = (expected >= SIMILAR_WORDS).then_some(expected);
                assert_eq!(likeness(one, other), expected, "{one} / {other}");
                similar += usize::from(expected.is_some());
            }
        }
        assert!(similar > LONG.len(), "{similar}");
    }

    #[test]
    fn a_long_text_is_not_compared_by_letters() {
        let [short, long] =
            [LONGEST_BY_LETTERS, LONGEST_BY_LETTERS + 1].map(|length| "退".repeat(length - 1));
        assert!(likeness(&format!("{short}a"), &format!("{short}b")).is_some());
        assert!(likeness(&format!("{long}a"), &format!("{long}b")).is_none());
        assert_eq!(likeness(&long, &long), Some(1.0));
    }

    #[test]
    fn texts_with_nothing_but_small_words_are_alike_if_they_are_the_same() {
        assert_eq!(likeness("It is all by the", "it is ALL by the"), Some(1.0));
        assert_eq!(likeness("A", "a"), Some(1.0));
        assert_eq!(likeness("of", "by"), None);
        assert_eq!(likeness("Pay", "Pan"), None);
        assert_eq!(likeness("Typo", "Typos"), None);
        assert_eq!(likeness("Typos", "Typo"), None);
    }

    #[test]
    fn two_forms_of_a_single_word_are_the_same() {
        assert_eq!(likeness("Testing", "The tests"), Some(1.0));
        assert_eq!(likeness("Testing", "The weather"), None);
    }
}
