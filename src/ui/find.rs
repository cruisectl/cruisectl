//! Finds what the user can do by the user's own words.

use super::key::{Key, display, parse_sequence};
use super::suggest::distance;

/// What means the same to somebody who searches. Only words that are in the text or
/// the command of something, and what people call that elsewhere.
const SAME: &[&[&str]] = &[
    &["story", "ticket", "issue", "card", "task"],
    &["pull request", "pr", "merge request", "mr"],
    &["run", "workflow", "pipeline", "build", "job", "ci"],
    &["run again", "rerun", "retry", "restart"],
    &["agent", "session"],
    &["shell", "terminal", "console"],
    &["sprint", "iteration", "plan"],
    &["log time", "log work", "worklog"],
    &["open", "show", "view", "go to"],
    &["new", "create", "add"],
    &["edit", "update"],
    &["answer", "reply"],
    &["comment", "write comment"],
    &["complete", "finish"],
    &["stop", "cancel", "abort"],
    &["sync", "refresh", "reload"],
    &["search", "find"],
    &["pane", "window"],
    &["full screen", "fullscreen", "zoom"],
    &["key", "shortcut"],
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
    /// Another word for the same.
    Same,
    Start,
    Part,
    /// Perhaps the user is about to type another word for the same.
    StartOfSame,
    Typo,
}

/// What fits to the words of the user.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The best first. What fits equally well keeps its order.
    pub places: Vec<usize>,
    /// Whether it fits only if the user made a typo, so perhaps none of it is meant.
    pub is_guess: bool,
}

/// All that fits to what was typed.
///
/// Typos count only if nothing fits without one. So search everything at once and
/// split what was found, not the other way round.
pub fn find(typed: &str, among: &[Findable]) -> Found {
    if typed.trim().chars().count() > LONGEST {
        return Found::default();
    }
    let search = Search::new(typed);
    let fits = among.iter().enumerate();
    let fits = fits.filter_map(|(index, one)| Some((search.fit(one)?, index)));
    let mut fits: Vec<_> = fits.collect();
    fits.sort_unstable();
    let is_guess = fits
        .first()
        .is_some_and(|((worst, _), _)| *worst == Fit::Typo);
    if !is_guess {
        fits.retain(|((worst, _), _)| *worst < Fit::Typo);
    }
    Found {
        places: fits.into_iter().map(|(_, index)| index).collect(),
        is_guess,
    }
}

/// What was typed, ready to be compared.
struct Search {
    text: String,
    keys: Vec<Key>,
    words: Vec<String>,
    parts: Vec<Part>,
}

impl Search {
    fn new(typed: &str) -> Self {
        let text = typed.trim();
        let words = words(text);
        Self {
            text: text.to_string(),
            keys: parse_sequence(text).unwrap_or_default(),
            parts: parts(&words),
            words,
        }
    }

    /// The part that fits worst, and then all of them together.
    fn fit(&self, one: &Findable) -> Option<(Fit, usize)> {
        let texts = one.texts.iter().chain(one.commands);
        let texts: Vec<_> = texts.map(|text| words(text)).collect();
        let is_text = !self.words.is_empty() && texts.contains(&self.words);
        if is_text || self.is_key(one.keys) {
            return Some((Fit::Exact, 0));
        }
        if self.is_start_of_key(one.keys) {
            return Some((Fit::Start, 0));
        }
        if self.words.is_empty() {
            // Signs are no words, so they can only be a key.
            let is_nothing = self.text.trim_start_matches(':').is_empty();
            return is_nothing.then_some((Fit::Word, 0));
        }
        let fits: Option<Vec<_>> = self.parts.iter().map(|part| part.fit(&texts)).collect();
        let fits = fits?;
        let all = fits.iter().map(|fit| *fit as usize).sum();
        Some((fits.into_iter().max()?, all))
    }

    /// As it is shown, or as it is written in the settings.
    fn is_key(&self, keys: &[Vec<Key>]) -> bool {
        let mut keys = keys.iter();
        keys.any(|keys| *keys == self.keys || display(keys) == self.text)
    }

    /// Without Ctrl or Alt it is rather the start of a word.
    fn is_start_of_key(&self, keys: &[Vec<Key>]) -> bool {
        let is_key = self.keys.first().is_some_and(|key| key.has_modifier());
        is_key && keys.iter().any(|keys| keys.starts_with(&self.keys))
    }
}

/// A word that was typed, or a name of two words from [`SAME`].
struct Part {
    words: Vec<String>,
    /// What else it can mean: all names for it, and how sure that is.
    others: Vec<(Fit, Vec<Vec<String>>)>,
}

impl Part {
    fn new(words: Vec<String>) -> Self {
        let others = SAME.iter().filter_map(|names| {
            let fit = names.iter().filter_map(|name| fit_of_name(&words, name));
            Some((
                fit.min()?,
                names.iter().map(|name| self::words(name)).collect(),
            ))
        });
        Self {
            others: others.collect(),
            words,
        }
    }

    /// How well it fits to the best place in the texts.
    fn fit(&self, texts: &[Vec<String>]) -> Option<Fit> {
        let all = || texts.iter().flatten();
        let fits = self.words.iter();
        let fits: Option<Vec<_>> = fits
            .map(|typed| all().filter_map(|word| fit_of_word(typed, word)).min())
            .collect();
        let as_typed = fits.and_then(|fits| fits.into_iter().max());
        let is_there = |name: &Vec<String>| {
            let mut places = texts.iter().flat_map(|text| text.windows(name.len()));
            places.any(|place| is_same(place, name))
        };
        let others = self.others.iter();
        let others = others.filter(|(_, names)| names.iter().any(is_there));
        others.map(|(fit, _)| *fit).chain(as_typed).min()
    }
}

fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    words.map(str::to_string).collect()
}

fn parts(words: &[String]) -> Vec<Part> {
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
        let names = SAME.iter().copied().flatten();
        let count = names.map(|name| {
            let count = self::words(name).len().min(left.len());
            // A typo is too vague for two words: "merge pr" isn't "merge re".
            let fit = fit_of_name(&left[..count], name);
            let is_name = fit.is_some_and(|fit| fit < Fit::Typo);
            if is_name { count } else { 1 }
        });
        let count = count.max().unwrap_or(1);
        parts.push(Part::new(left.drain(..count).collect()));
    }
    parts
}

fn fit_of_word(typed: &str, word: &str) -> Option<Fit> {
    if singular(typed) == singular(word) {
        return Some(Fit::Word);
    }
    if word.starts_with(typed) {
        return Some(Fit::Start);
    }
    if is_long_enough(typed) && word.contains(typed) {
        return Some(Fit::Part);
    }
    is_typo(typed, word).then_some(Fit::Typo)
}

/// How well this fits to one of the names in [`SAME`].
fn fit_of_name(typed: &[String], name: &str) -> Option<Fit> {
    if is_same(typed, &words(name)) {
        return Some(Fit::Same);
    }
    let typed = typed.join(" ");
    if is_long_enough(&typed) && name.starts_with(&typed) {
        return Some(Fit::StartOfSame);
    }
    is_typo(&typed, name).then_some(Fit::Typo)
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

/// Longer words may have more mistakes. The first letter is mostly right. The word
/// may not be finished yet.
fn is_typo(typed: &str, word: &str) -> bool {
    let count = typed.chars().count();
    let most = match count {
        ..4 => return false,
        4..8 => 1,
        _ => 2,
    };
    if typed.chars().next() != word.chars().next() {
        return false;
    }
    let mut starts = (count - most..=count + most).map(|count| {
        let start: String = word.chars().take(count).collect();
        start
    });
    starts.any(|start| distance(typed, &start) <= most || has_swapped(typed, &start))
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
