//! Why files that Git ignores can't be copied into a work folder, and what to do about it.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::refused::listed;

/// Why no file was copied, with all that are in the way.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub struct NotGiven(pub Vec<(PathBuf, WhyNot)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhyNot {
    /// The path, or a link there, leads out of the repo or into its Git folder.
    Outside,
    Missing,
    /// Such as a folder.
    NoFile,
    TooLarge,
    /// Git reads it as its own, so it could take the protection from the others.
    Rules,
    Submodule,
    /// The main branch and this one have it.
    Known,
    /// Only the main branch has it.
    OnMain,
    /// This branch or its index has it, but not the main branch.
    InBranch,
    /// Neither on the main branch nor in the work folder, so it could get into a commit.
    NotIgnored,
    /// A rule that only the work folder has can be from an agent.
    NotIgnoredOnMain,
    NotIgnoredHere,
    /// The same three, and it is in the work folder already.
    Unprotected,
    UnprotectedOnMain,
    UnprotectedHere,
    /// Something else than a file is there in the work folder.
    InTheWay,
}

impl WhyNot {
    const ALL: [Self; 16] = [
        Self::Outside,
        Self::Missing,
        Self::NoFile,
        Self::TooLarge,
        Self::Rules,
        Self::Submodule,
        Self::Known,
        Self::OnMain,
        Self::InBranch,
        Self::NotIgnored,
        Self::NotIgnoredOnMain,
        Self::NotIgnoredHere,
        Self::Unprotected,
        Self::UnprotectedOnMain,
        Self::UnprotectedHere,
        Self::InTheWay,
    ];

    /// Whether a rule in a `.gitignore` is missing.
    pub(super) fn is_about_rules(self) -> bool {
        matches!(
            self,
            Self::NotIgnored | Self::NotIgnoredOnMain | Self::NotIgnoredHere
        )
    }

    /// The same for a file that is in the work folder already.
    pub(super) fn already_there(self) -> Self {
        match self {
            Self::NotIgnored => Self::Unprotected,
            Self::NotIgnoredOnMain => Self::UnprotectedOnMain,
            Self::NotIgnoredHere => Self::UnprotectedHere,
            other => other,
        }
    }

    fn sentence(self, files: &str) -> String {
        match self {
            Self::Outside => format!(
                "Outside of your folder of the repo, or in its Git folder: {files}. Name only \
                 files inside of it."
            ),
            Self::Missing => format!(
                "Missing in your folder of the repo: {files}. Create them there, or don't name \
                 them any more."
            ),
            Self::NoFile => format!("Not a file: {files}. Name each file on its own."),
            Self::TooLarge => format!(
                "Too large, since one file can have 5 MB and all together 50 MB: {files}. Name \
                 fewer or smaller files."
            ),
            Self::Known => format!(
                "Already in the repo: {files}. The work folder has them from there, so don't \
                 name them."
            ),
            Self::Rules => format!(
                "Git reads these files itself, so they could make it take the other copies: \
                 {files}. Don't name them."
            ),
            Self::Submodule => {
                format!("In a submodule, where agents can't see them: {files}. Don't name them.")
            }
            Self::OnMain => format!(
                "On the main branch, but not in this branch: {files}. The repo decides about \
                 them, so don't name them. If the branch is only older, merge the main branch \
                 into it."
            ),
            Self::InBranch => format!(
                "In a commit of the story's branch, or marked for the next one, but not on the \
                 main branch: {files}. If they hold secrets, take them out there before anybody \
                 pushes. If they belong to the story, don't name them any more."
            ),
            Self::Unprotected => format!(
                "Already in the work folder, but not ignored by Git, so a commit could take \
                 them: {files}. Add them to .gitignore on the main branch, push that, and add \
                 them in the work folder too, or delete them there."
            ),
            Self::UnprotectedOnMain => format!(
                "Already in the work folder, but not ignored by Git on the main branch: {files}. \
                 Add them to .gitignore on the main branch and push that."
            ),
            Self::UnprotectedHere => format!(
                "Already in the work folder, but not ignored by Git, so a commit could take \
                 them: {files}. Add them to .gitignore in the work folder, or delete them there."
            ),
            Self::NotIgnored => format!(
                "Not ignored by Git, so they could get into a commit: {files}. Add them to \
                 .gitignore on the main branch, push that, and add them in the work folder too."
            ),
            Self::NotIgnoredOnMain => format!(
                "Not ignored by Git on the main branch: {files}. Add them to .gitignore on the \
                 main branch and push that."
            ),
            Self::NotIgnoredHere => format!(
                "Not ignored by Git in the work folder, so they could get into a commit: \
                 {files}. Add them to .gitignore in the work folder."
            ),
            Self::InTheWay => format!(
                "In the work folder, something that isn't a file is in the way: {files}. Move \
                 it away."
            ),
        }
    }
}

impl fmt::Display for NotGiven {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("No file was copied this time.")?;
        for why in WhyNot::ALL {
            let files = self.0.iter().filter(|(_, other)| *other == why);
            let files: Vec<&Path> = files.map(|(path, _)| path.as_path()).collect();
            if !files.is_empty() {
                write!(f, " {}", why.sentence(&listed(files.into_iter())))?;
            }
        }
        Ok(())
    }
}

/// The work folders whose user was told to add a rule to `.gitignore`, since this program has
/// started.
#[derive(Debug, Default)]
pub(super) struct MissingRules(Mutex<HashSet<PathBuf>>);

impl MissingRules {
    pub fn is_missing_in(&self, folder: &Path) -> bool {
        self.folders().contains(folder)
    }

    pub fn set_missing(&self, folder: &Path, is_missing: bool) {
        if is_missing {
            self.folders().insert(folder.into());
        } else {
            self.folders().remove(folder);
        }
    }

    fn folders(&self) -> MutexGuard<'_, HashSet<PathBuf>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::{NotGiven, WhyNot};

    /// A rule that is only in the user's folder doesn't help, so main has to be pushed.
    #[test]
    fn the_message_names_where_each_rule_is_missing() {
        let main = "on the main branch";
        let here = "in the work folder";
        for (why, places) in [
            (WhyNot::NotIgnored, [true, true]),
            (WhyNot::NotIgnoredOnMain, [true, false]),
            (WhyNot::NotIgnoredHere, [false, true]),
        ] {
            for why in [why, why.already_there()] {
                let text = NotGiven(vec![("local.key".into(), why)]).to_string();
                let (_, to_do) = text.split_once("local.key. ").expect("what to do");
                let named = [main, here].map(|place| to_do.contains(place));
                assert_eq!(named, places, "{text}");
                assert_eq!(to_do.contains("push"), places[0], "{text}");
            }
            let there = NotGiven(vec![("local.key".into(), why.already_there())]);
            let there = there.to_string();
            assert!(there.contains("Already in the work folder"), "{there}");
        }
    }
}
