//! Finds story keys in the texts of a pull request.

use std::collections::HashSet;

use super::{StoryKey, leading_number};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub key: StoryKey,
    pub place: MentionPlace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionPlace {
    Branch,
    Title,
    Body,
}

/// Everything that looks like a key, once per place and in capitals. `UTF-8`
/// looks like one too: only the caller knows which projects exist.
pub fn mentions(branch: &str, title: &str, body: &str) -> Vec<Mention> {
    [
        (MentionPlace::Branch, branch),
        (MentionPlace::Title, title),
        (MentionPlace::Body, body),
    ]
    .into_iter()
    .flat_map(|(place, text)| {
        let keys = keys(text).into_iter();
        keys.map(move |key| Mention { key, place })
    })
    .collect()
}

fn keys(text: &str) -> Vec<StoryKey> {
    let mut seen = HashSet::new();
    text.match_indices('-')
        .filter_map(|(dash, _)| Some((project(&text[..dash])?, number(&text[dash + 1..])?)))
        .map(|(project, number)| format!("{}-{number}", project.to_ascii_uppercase()))
        .filter(|key| seen.insert(key.clone()))
        .map(StoryKey)
        .collect()
}

/// The name of a project at the end of the text: a letter, then at least one
/// more letter or digit. `_` ends a name, since Jira Cloud allows none in it.
fn project(text: &str) -> Option<&str> {
    let before = text.trim_end_matches(|c: char| c.is_ascii_alphanumeric());
    let name = &text[before.len()..];
    let is_whole = !before.ends_with(char::is_alphanumeric);
    let is_name = name.len() > 1 && name.starts_with(|c: char| c.is_ascii_alphabetic());
    (is_whole && is_name).then_some(name)
}

/// The number of a story at the start of the text.
fn number(text: &str) -> Option<&str> {
    leading_number(text).map(|(number, _)| number)
}
