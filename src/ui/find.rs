//! Finds what the user can do by the user's own words.

use super::key::{Key, display, parse_sequence};
use super::suggest::distance;

/// What means the same to somebody who searches. Only words that are in the text or
/// the command of something, and what people call that elsewhere.
const SAME: &[&[&str]] = &[
    &["story", "ticket", "issue", "card", "task"],
    &["pull request", "pr", "merge request"],
    &["run", "workflow", "pipeline", "build", "job", "ci"],
    &["agent", "session"],
    &["shell", "terminal", "console"],
    &["sprint", "iteration", "plan"],
    &["new", "create", "add"],
    &["sync", "refresh", "update"],
    &["search", "find"],
    &["pane", "window"],
    &["quit", "exit"],
];

/// They say nothing about what is meant.
const ARTICLES: [&str; 3] = ["a", "an", "the"];

/// Shorter ones would be in the middle of too many words.
const SHORTEST_PART: usize = 3;

/// In letters. No text of ours is that long, so it was pasted by mistake.
const LONGEST: usize = 100;

/// Something that can be found.
#[derive(Debug)]
pub struct Findable<'a> {
    /// What it does. The key and the command may say it in different words.
    pub texts: Vec<&'a str>,
    /// The names of its command, without the colon.
    pub commands: &'a [&'a str],
    pub keys: &'a [Vec<Key>],
}

/// How well something fits, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// It is the whole text, the command or the key.
    Exact,
    Word,
    Start,
    Part,
    /// Another word for the same.
    Same,
    Typo,
}

/// The places of all that fits to what was typed, the best first. What fits
/// equally well keeps its order.
pub fn find(typed: &str, among: &[Findable]) -> Vec<usize> {
    if typed.trim().chars().count() > LONGEST {
        return Vec::new();
    }
    let search = Search::new(typed);
    let found = search.all(among, false);
    if found.is_empty() {
        return search.all(among, true);
    }
    found
}

/// What was typed, ready to be compared.
struct Search {
    text: String,
    keys: Option<Vec<Key>>,
    words: Vec<String>,
    /// The same words, but a name of two words from [`SAME`] is one part.
    parts: Vec<Vec<String>>,
}

impl Search {
    fn new(typed: &str) -> Self {
        let text = typed.trim();
        let words = words(text);
        Self {
            text: text.to_string(),
            keys: parse_sequence(text).ok(),
            parts: parts(&words),
            words,
        }
    }

    fn all(&self, among: &[Findable], with_typos: bool) -> Vec<usize> {
        let fits = among.iter().enumerate();
        let fits = fits.filter_map(|(index, one)| Some((self.fit(one, with_typos)?, index)));
        let mut fits: Vec<_> = fits.collect();
        fits.sort_unstable();
        fits.into_iter().map(|(_, index)| index).collect()
    }

    /// The part that fits worst, and then all of them together.
    fn fit(&self, one: &Findable, with_typos: bool) -> Option<(Fit, usize)> {
        let texts = one.texts.iter().chain(one.commands);
        let texts: Vec<_> = texts.map(|text| words(text)).collect();
        let is_text = !self.words.is_empty() && texts.contains(&self.words);
        if is_text || self.is_key(one.keys) {
            return Some((Fit::Exact, 0));
        }
        if self.words.is_empty() {
            // Signs are no words, so they can only be a key.
            let is_nothing = self.text.trim_start_matches(':').is_empty();
            return is_nothing.then_some((Fit::Word, 0));
        }
        let fits = self.parts.iter();
        let fits: Option<Vec<_>> = fits.map(|part| fit(part, &texts, with_typos)).collect();
        let fits = fits?;
        let all = fits.iter().map(|fit| *fit as usize).sum();
        Some((fits.into_iter().max()?, all))
    }

    /// As it is shown, or as it is written in the settings.
    fn is_key(&self, keys: &[Vec<Key>]) -> bool {
        let mut keys = keys.iter();
        keys.any(|keys| self.keys.as_ref() == Some(keys) || display(keys) == self.text)
    }
}

fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    words.map(str::to_string).collect()
}

fn parts(words: &[String]) -> Vec<Vec<String>> {
    let is_article = |word: &&String| ARTICLES.contains(&word.as_str());
    let needed: Vec<_> = words.iter().filter(|word| !is_article(word)).collect();
    // Perhaps the start of another word.
    let mut left = if needed.is_empty() {
        words.to_vec()
    } else {
        needed.into_iter().cloned().collect()
    };
    let mut parts = Vec::new();
    while !left.is_empty() {
        let names = SAME.iter().copied().flatten().map(|name| self::words(name));
        let starts =
            names.filter(|name| left.len() >= name.len() && is_same(&left[..name.len()], name));
        let count = starts.map(|name| name.len()).max().unwrap_or(1);
        parts.push(left.drain(..count).collect());
    }
    parts
}

/// How well a part fits to the best place in the texts.
fn fit(part: &[String], texts: &[Vec<String>], with_typos: bool) -> Option<Fit> {
    let all = || texts.iter().flatten();
    let fits = part.iter();
    let fits: Option<Vec<_>> = fits
        .map(|typed| all().filter_map(|word| fit_of_word(typed, word)).min())
        .collect();
    if let Some(fit) = fits.and_then(|fits| fits.into_iter().max()) {
        return Some(fit);
    }
    let is_there = |name: &&str| {
        let name = words(name);
        let mut places = texts.iter().flat_map(|text| text.windows(name.len()));
        places.any(|place| is_same(place, &name))
    };
    let mut groups = SAME
        .iter()
        .filter(|names| names.iter().any(|name| is_there(&name)));
    if groups
        .clone()
        .any(|names| names.iter().any(|name| is_name(part, name)))
    {
        return Some(Fit::Same);
    }
    let [typed] = part else { return None };
    let has_typo = with_typos
        && (all().any(|word| is_typo(typed, word))
            || groups.any(|names| names.iter().any(|name| is_typo(typed, name))));
    has_typo.then_some(Fit::Typo)
}

fn fit_of_word(typed: &str, word: &str) -> Option<Fit> {
    if singular(typed) == singular(word) {
        return Some(Fit::Word);
    }
    if word.starts_with(typed) {
        return Some(Fit::Start);
    }
    (is_long_enough(typed) && word.contains(typed)).then_some(Fit::Part)
}

/// Whether this is one of the names in [`SAME`], or the start of one.
fn is_name(part: &[String], name: &str) -> bool {
    let is_start = |typed: &String| {
        is_long_enough(typed) && !name.contains(' ') && name.starts_with(typed.as_str())
    };
    is_same(part, &words(name)) || matches!(part, [typed] if is_start(typed))
}

fn is_long_enough(typed: &str) -> bool {
    typed.chars().count() >= SHORTEST_PART
}

fn is_same(words: &[String], others: &[String]) -> bool {
    let words = words.iter().map(|word| singular(word));
    words.eq(others.iter().map(|word| singular(word)))
}

/// Only for comparing: "status" gets shorter too.
fn singular(word: &str) -> String {
    if let Some(start) = word.strip_suffix("ies") {
        return format!("{start}y");
    }
    word.strip_suffix('s').unwrap_or(word).to_string()
}

/// Longer words may have more mistakes. The first letter is mostly right.
fn is_typo(typed: &str, word: &str) -> bool {
    let (count, others) = (typed.chars().count(), word.chars().count());
    let most = match count {
        ..4 => return false,
        4..8 => 1,
        _ => 2,
    };
    // Counting the changes takes long for a long text.
    count.abs_diff(others) <= most
        && typed.chars().next() == word.chars().next()
        && (distance(typed, word) <= most || has_swapped(typed, word))
}

/// Whether two letters beside each other changed places, which [`distance`]
/// counts as two changes.
fn has_swapped(typed: &str, word: &str) -> bool {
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

#[cfg(test)]
mod tests;
