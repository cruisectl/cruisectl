//! The story in which an agent writes the guide that a repo lacks.

use crate::clean::clean;

const TITLE: &str = "Write a short guide for agents in";

/// What the form of this story begins with. The user reads and changes it before anybody else
/// sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideStory {
    /// With the full name of the repo, which [`GuideStory::is_title_for`] finds again.
    pub title: String,
    /// Markdown.
    pub text: String,
}

impl GuideStory {
    pub fn of(repo: &str) -> Self {
        let repo = clean(repo);
        Self {
            title: format!("{TITLE} {repo}"),
            text: format!(
                "Coding agents read a guide such as `AGENTS.md` before they work in a repo. \
                 `{repo}` has no `AGENTS.md` or `CLAUDE.md` in its top folder that says how to \
                 work there.\n\
                 \n\
                 ## What belongs in it\n\
                 \n\
                 - How to build, test, lint and format, with the exact commands\n\
                 - Where the important parts of the code are, in a few lines\n\
                 - The rules that the repo already has, and what nobody may touch\n\
                 \n\
                 ## Acceptance criteria\n\
                 \n\
                 - [ ] `AGENTS.md` is in the top folder and has fewer than 60 lines.\n\
                 - [ ] Each command in it was run. The pull request names those that didn't work \
                 or couldn't be tried, and the guide doesn't call them tested.\n\
                 - [ ] Each rule in it follows from a file of the repo. No rule is made up, and \
                 open questions are in the pull request.\n\
                 - [ ] What an `AGENTS.md` or `CLAUDE.md` of the repo already says is kept.\n\
                 - [ ] Rules for agents under other names were looked for, such as `GEMINI.md`, \
                 `.github/copilot-instructions.md` or those of an editor. The guide has what \
                 still holds of them.\n\
                 - [ ] No other file has changed.\n"
            ),
        }
    }

    /// Whether this is the title of the story for this repo, maybe with the start from a
    /// template. One that only mentions the repo says nothing about where the work is.
    pub fn is_title_for(title: &str, repo: &str) -> bool {
        let (title, wanted) = (title.trim_end(), Self::of(repo).title);
        let Some((before, end)) = title
            .len()
            .checked_sub(wanted.len())
            .and_then(|at| title.split_at_checked(at))
        else {
            return false;
        };
        end.eq_ignore_ascii_case(&wanted) && !before.ends_with(char::is_alphanumeric)
    }
}
