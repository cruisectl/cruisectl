//! Why files that Git ignores can't be copied into a work folder, and what to do about it.

use std::fmt;
use std::path::{Path, PathBuf};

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
    /// So it could get into a commit.
    NotIgnored,
    NotIgnoredOnMain,
    NotIgnoredHere,
    /// The same, and it is in the work folder already.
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
            Self::NotIgnoredOnMain => format!(
                "Missing an ignore rule on the main branch: {files}. Add them to .gitignore on \
                 the main branch."
            ),
            Self::UnprotectedOnMain => format!(
                "Already in the work folder and missing an ignore rule on the main branch: \
                 {files}. Add them to .gitignore on the main branch."
            ),
            Self::NotIgnored | Self::NotIgnoredHere | Self::Unprotected | Self::UnprotectedHere => {
                let place = match self {
                    Self::NotIgnoredHere | Self::UnprotectedHere => "in the work folder",
                    _ => "on the main branch and in the work folder",
                };
                if self.already_there() == self {
                    format!(
                        "Already in the work folder, but not ignored by Git, so a commit could take \
                         them: {files}. Add them to .gitignore {place}, or delete them from the work folder."
                    )
                } else {
                    format!(
                        "Not ignored by Git, so they could get into a commit: {files}. Add them to \
                         .gitignore {place}."
                    )
                }
            }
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

#[cfg(test)]
mod tests {
    use super::{NotGiven, WhyNot};

    #[test]
    fn the_message_names_where_each_rule_is_missing() {
        for (why, place) in [
            (WhyNot::NotIgnoredOnMain, "on the main branch"),
            (WhyNot::NotIgnoredHere, "in the work folder"),
            (
                WhyNot::NotIgnored,
                "on the main branch and in the work folder",
            ),
        ] {
            let instruction = format!("Add them to .gitignore {place}");
            let message = NotGiven(vec![("local.key".into(), why)]).to_string();
            assert!(message.contains(&format!("{instruction}.")));

            let existing = NotGiven(vec![("local.key".into(), why.already_there())]).to_string();
            assert!(existing.contains("Already in the work folder"));
            if why == WhyNot::NotIgnoredOnMain {
                assert!(existing.contains(&format!("{instruction}.")));
                assert!(!existing.contains("a commit could take"));
            } else {
                assert!(existing.contains(&format!(
                    "{instruction}, or delete them from the work folder."
                )));
            }
        }
    }
}
