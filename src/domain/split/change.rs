//! What the user changes about a proposed split before they use it.

use serde::{Deserialize, Serialize};

use super::{ProposedPart, ProposedSplit};
use crate::domain::{PrId, Sha};

/// With fewer, nothing is split.
pub const FEWEST_PARTS: usize = 2;
/// How many characters the title of a part can have.
pub const TITLE_OF_PART: usize = 200;

/// The parts as the user wants them. They stay on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitChange {
    pub pr: PrId,
    /// The commit that the proposal is about.
    pub head: Sha,
    /// As the user saw them. They can have changed them in another window since.
    pub seen: Vec<ProposedPart>,
    pub parts: Vec<ProposedPart>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Start,
    End,
}

impl Toward {
    fn from(self, place: usize) -> Option<usize> {
        match self {
            Self::Start => place.checked_sub(1),
            Self::End => place.checked_add(1),
        }
    }
}

/// Why the parts stay as they were.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotKept {
    /// They aren't what the user saw any more.
    Others,
    /// Nobody could split it like that.
    Impossible,
}

impl ProposedSplit {
    /// What an AI has proposed, whatever the user has changed.
    pub fn proposed(&self) -> &[ProposedPart] {
        self.by_ai.as_deref().unwrap_or(&self.parts)
    }

    /// Takes the parts that the user wants. If those are the ones of the AI, nothing is
    /// changed any more.
    pub fn keep(&mut self, seen: &[ProposedPart], parts: Vec<ProposedPart>) -> Result<(), NotKept> {
        if self.parts != seen {
            return Err(NotKept::Others);
        }
        let is_possible = |part: &ProposedPart| {
            is_title(&part.title)
                && are_places(&part.files, self.files.len())
                && are_places(&part.criteria, self.criteria.len())
        };
        if parts.len() < FEWEST_PARTS || !parts.iter().all(is_possible) {
            return Err(NotKept::Impossible);
        }
        let by_ai = self.proposed().to_vec();
        self.by_ai = (parts != by_ai).then_some(by_ai);
        self.parts = parts;
        Ok(())
    }

    /// `false` if this is no title. Blanks around it don't count.
    pub fn rename(&mut self, part: usize, title: &str) -> bool {
        let title = title.trim();
        let part = self.parts.get_mut(part).filter(|_| is_title(title));
        part.map(|part| part.title = title.into()).is_some()
    }

    /// Makes this part and the next one a single one, with the title of this one.
    pub fn join(&mut self, part: usize) -> bool {
        if self.parts.len() <= FEWEST_PARTS || part + 1 >= self.parts.len() {
            return false;
        }
        let next = self.parts.remove(part + 1);
        let part = &mut self.parts[part];
        part.words = format!("{}\n\n{}", part.words, next.words);
        add(&mut part.files, &next.files);
        add(&mut part.criteria, &next.criteria);
        true
    }

    /// What only this part has is in none after that.
    pub fn drop_part(&mut self, part: usize) -> bool {
        let can_go = self.parts.len() > FEWEST_PARTS && part < self.parts.len();
        if can_go {
            self.parts.remove(part);
        }
        can_go
    }

    /// Returns its new place.
    pub fn move_part(&mut self, part: usize, toward: Toward) -> Option<usize> {
        let to = toward.from(part).filter(|to| *to < self.parts.len())?;
        self.parts.swap(part, to);
        Some(to)
    }

    /// Takes the file out of one part and puts it into another. `None` stands for the files
    /// that are in no part. `false` if it isn't there.
    pub fn move_file(&mut self, file: usize, from: Option<usize>, to: Option<usize>) -> bool {
        let has = |part: usize| self.parts.get(part).map(|part| part.files.contains(&file));
        let is_there = match from {
            Some(part) => has(part) == Some(true),
            None => file < self.files.len() && self.uses()[file] == 0,
        };
        let is_place = to.is_none_or(|part| has(part).is_some());
        if !is_there || !is_place || from == to {
            return false;
        }
        if let Some(part) = from {
            self.parts[part].files.retain(|one| *one != file);
        }
        if let Some(part) = to {
            add(&mut self.parts[part].files, &[file]);
        }
        true
    }
}

fn is_title(title: &str) -> bool {
    let is_one_row = !title.chars().any(char::is_control);
    !title.trim().is_empty() && is_one_row && title.chars().count() <= TITLE_OF_PART
}

/// Whether each is one of so many, and there only once.
fn are_places(places: &[usize], of: usize) -> bool {
    let mut sorted = places.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted.len() == places.len() && sorted.last().is_none_or(|last| *last < of)
}

fn add(places: &mut Vec<usize>, more: &[usize]) {
    for place in more {
        if !places.contains(place) {
            places.push(*place);
        }
    }
}

#[cfg(test)]
mod tests;
