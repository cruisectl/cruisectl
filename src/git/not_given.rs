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
    /// The same, and it is in the work folder already.
    Unprotected,
    /// Something else than a file is there in the work folder.
    InTheWay,
}

impl WhyNot {
    const ALL: [Self; 12] = [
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
        Self::Unprotected,
        Self::InTheWay,
    ];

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
                 them: {files}. Add them to .gitignore on the main branch and in the work \
                 folder, or delete them there."
            ),
            Self::NotIgnored => format!(
                "Not ignored by Git, so they could get into a commit: {files}. Add them to \
                 .gitignore on the main branch and in the work folder."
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
