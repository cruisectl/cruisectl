//! How a change that is too big could become several pull requests. An AI proposes it, and
//! the user decides.

use serde::{Deserialize, Serialize};

use super::HintGap;

/// What is in no part has to be seen, or a split would lose it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedSplit {
    /// Why it is split so, or why it should stay one.
    pub why: String,
    /// In the order in which the AI would send them to the team. It was asked to let each one
    /// need only those before it, but nobody has checked that. None if the change should stay
    /// one.
    pub parts: Vec<ProposedPart>,
    /// All changed files that people have to read.
    pub files: Vec<SplitFile>,
    /// The files that a program wrote. They follow from the others.
    pub generated: Vec<String>,
    /// All criteria of the story.
    pub criteria: Vec<String>,
    /// How many files the AI named that the pull request doesn't have.
    pub made_up: usize,
    /// What the AI didn't get.
    pub gaps: Vec<HintGap>,
}

/// One pull request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedPart {
    pub title: String,
    pub words: String,
    /// Their places in the files of the split. Empty if the AI named none that we know for
    /// sure. The part stays all the same, because those after it may need it.
    pub files: Vec<usize>,
    /// Their places in the criteria of the split.
    pub criteria: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitFile {
    pub path: String,
    pub lines: u32,
}

/// How many changed lines a part has. Nobody knows yet which lines of a file belong to which
/// of its parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartLines {
    pub least: u32,
    pub most: u32,
}

impl ProposedSplit {
    pub fn is_one_whole(&self) -> bool {
        self.parts.is_empty()
    }

    /// Whether more than one part changes the file at this place.
    pub fn is_shared(&self, file: usize) -> bool {
        let parts = self.parts.iter();
        parts.filter(|part| part.files.contains(&file)).count() > 1
    }

    /// The files that are in no part.
    pub fn files_left(&self) -> Vec<&SplitFile> {
        self.left(&self.files, |part| &part.files)
    }

    /// The criteria that no part with a known file meets, as far as the AI says.
    pub fn criteria_left(&self) -> Vec<&String> {
        self.left(&self.criteria, |part| &part.criteria)
    }

    pub fn lines_of(&self, part: &ProposedPart) -> PartLines {
        let mut lines = PartLines { least: 0, most: 0 };
        for place in &part.files {
            let file = self.files.get(*place);
            let count = file.map_or(0, |file| file.lines);
            lines.most = lines.most.saturating_add(count);
            if !self.is_shared(*place) {
                lines.least = lines.least.saturating_add(count);
            }
        }
        lines
    }

    fn left<'a, T>(&self, all: &'a [T], of: fn(&ProposedPart) -> &Vec<usize>) -> Vec<&'a T> {
        let known = |part: &&ProposedPart| !part.files.is_empty();
        let is_left = |place: &usize| {
            let mut parts = self.parts.iter().filter(known);
            !parts.any(|part| of(part).contains(place))
        };
        let all = all.iter().enumerate();
        let left = all.filter(|(place, _)| !self.is_one_whole() && is_left(place));
        left.map(|(_, one)| one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(files: &[usize], criteria: &[usize]) -> ProposedPart {
        ProposedPart {
            title: "Take cards".into(),
            words: "Adds the form.".into(),
            files: files.into(),
            criteria: criteria.into(),
        }
    }

    fn split(parts: Vec<ProposedPart>) -> ProposedSplit {
        let file = |(path, lines): (&str, u32)| SplitFile {
            path: path.into(),
            lines,
        };
        ProposedSplit {
            why: "The form can go first.".into(),
            parts,
            files: [("a.rs", 100), ("b.rs", 20), ("c.rs", 3)].map(file).into(),
            generated: vec!["Cargo.lock".into()],
            criteria: vec!["Visa works".into(), "Cash works".into()],
            made_up: 0,
            gaps: Vec::new(),
        }
    }

    #[test]
    fn what_is_in_no_part_is_named() {
        let split = split(vec![part(&[0], &[1]), part(&[2, 0], &[])]);
        let left: Vec<_> = split.files_left().iter().map(|file| &file.path).collect();
        assert_eq!(left, ["b.rs"]);
        assert_eq!(split.criteria_left(), ["Visa works"]);
    }

    /// Without a known file, nobody can say what would meet the criterion.
    #[test]
    fn a_part_without_a_file_meets_no_criterion() {
        let split = split(vec![
            part(&[0], &[0]),
            part(&[], &[0, 1]),
            part(&[1, 2], &[]),
        ]);
        assert_eq!(split.criteria_left(), ["Cash works"]);
    }

    /// Then nothing is missing anywhere.
    #[test]
    fn a_change_that_stays_one_has_nothing_left() {
        let whole = split(Vec::new());
        assert!(whole.is_one_whole() && !split(vec![part(&[0], &[])]).is_one_whole());
        assert_eq!(whole.files_left(), Vec::<&SplitFile>::new());
        assert_eq!(whole.criteria_left(), Vec::<&String>::new());
    }

    #[test]
    fn lines_of_a_file_in_two_parts_may_belong_to_either() {
        let split = split(vec![part(&[0, 1], &[]), part(&[0, 2], &[]), part(&[], &[])]);
        let shared: Vec<_> = (0..4).map(|file| split.is_shared(file)).collect();
        assert_eq!(shared, [true, false, false, false]);
        let lines: Vec<_> = split
            .parts
            .iter()
            .map(|part| split.lines_of(part))
            .collect();
        let wanted = [(20, 120), (3, 103), (0, 0)].map(|(least, most)| PartLines { least, most });
        assert_eq!(lines, wanted);
    }

    /// An older version may have saved it, or numbers from GitHub are nonsense.
    #[test]
    fn a_place_without_a_file_and_huge_numbers_do_no_harm() {
        let mut split = split(vec![part(&[0, 1, 9], &[7])]);
        split.files[0].lines = u32::MAX;
        let lines = split.lines_of(&split.parts[0]);
        assert_eq!((lines.least, lines.most), (u32::MAX, u32::MAX));
        assert_eq!(split.criteria_left().len(), 2);
    }
}
