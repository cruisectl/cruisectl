//! The story in which an agent writes the guide that a repo lacks.

use crate::clean::clean;

const TITLE: &str = "Write a short guide for agents in";

/// What the form of this story begins with. The user reads and changes it before anybody else
/// sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideStory {
    /// With the full name of the repo, which [`names_repo`] finds again.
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
                "Coding agents read `AGENTS.md` before they work in a repo. `{repo}` has none that \
                 says how to work there, so each agent has to guess.\n\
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
                 - [ ] What an `AGENTS.md`, `CLAUDE.md` or `GEMINI.md` of the repo already says \
                 is kept.\n\
                 - [ ] No other file has changed.\n"
            ),
        }
    }
}

/// Whether one word of this title is the full name of the repo, such as `shop/web`.
pub fn names_repo(title: &str, repo: &str) -> bool {
    let is_around = |c: char| !c.is_alphanumeric() && !matches!(c, '-' | '_');
    let mut words = title.split_whitespace();
    // A name can begin with a dot, but none ends with one.
    words.any(|word| {
        word.eq_ignore_ascii_case(repo) || word.trim_matches(is_around).eq_ignore_ascii_case(repo)
    })
}
