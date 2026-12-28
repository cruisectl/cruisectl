//! The names of branches for stories, and what they must not tell.

use std::hash::{BuildHasher, RandomState};

use crate::clean::clean;
use crate::config::DEFAULT_BRANCH;
use crate::domain::{Story, StoryKey, StoryService};
use crate::engine::linking::{LinkStories, story_of_branch};
use crate::git::{branch_name, up_to_key};

/// For repos that leave out the key.
const KEYLESS_BRANCH: &str = "{type}/{title}";
const TITLE: &str = "{title}";
/// So many signs has the code in a name that tells nothing.
const CODE_LONG: usize = 8;

/// Names for branches that must not tell anything. Nobody can find out the key by trying,
/// because the engine draws new numbers for them at each start.
#[derive(Clone, Default)]
pub(super) struct BranchCodes(RandomState);

impl BranchCodes {
    /// The same for this story until the engine ends, so that a start finds what the form has
    /// shown.
    fn of(&self, story: &StoryKey) -> String {
        let code = self.0.hash_one(story) & 0xffff_ffff;
        format!("change {code:0CODE_LONG$x}")
    }
}

/// What others must not read in the name of a branch.
#[derive(Clone, Copy)]
pub(super) struct UntoldInBranch<'a> {
    pub title: bool,
    /// What stands there if it is the key, and the title too.
    pub key: Option<&'a BranchCodes>,
}

impl UntoldInBranch<'_> {
    /// Why an agent that works by itself, and so pushes its branch, must not go on with the one
    /// that the story has already. `new` is the name that it would get now.
    pub(super) fn why_not(
        self,
        kept: &str,
        repo: &str,
        story: &StoryKey,
        new: &Result<String, String>,
    ) -> Option<String> {
        let its = LinkStories::of(StoryService::Jira, [story.clone()]);
        if self.key.is_some() && story_of_branch(kept, repo, &its).is_some() {
            return Some(format!(
                "The last agent worked on the branch {}, which has the key of the story in its \
                 name. Go on in a terminal, or set story_key = true in all folders of the repo.",
                clean(kept)
            ));
        }
        let is_like = |new: &String| new == kept || self.key.is_some() && is_like(new, kept);
        let is_fine = !self.title || new.as_ref().is_ok_and(is_like);
        // Nobody can tell whether the title is in it: it could be an older one.
        (!is_fine).then(|| {
            format!(
                "The last agent worked on the branch {}, which can have the title of the story in \
                 its name, and everybody may be able to see this repo. Go on in a terminal, or \
                 set public_story = true in all folders of the repo.",
                clean(kept)
            )
        })
    }
}

/// Whether they differ in nothing but the code, as after another start of the engine.
fn is_like(new: &str, kept: &str) -> bool {
    let code = |name: &str| {
        let (start, code) = name.split_at_checked(name.len().checked_sub(CODE_LONG)?)?;
        let is_code = code.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        is_code.then(|| start.to_owned())
    };
    code(new).is_some_and(|start| Some(start) == code(kept))
}

/// What all names of branches begin with for this story, whatever its title is.
pub(super) fn start_of_branches(
    repo: &str,
    pattern: &str,
    story: &Story,
    untold: UntoldInBranch<'_>,
) -> Result<String, String> {
    if untold.key.is_none() {
        return branch_of(repo, up_to_key(pattern), story, untold);
    }
    let pattern = keyless(pattern);
    let start = pattern.split(TITLE).next().unwrap_or_default();
    let start = start.trim_end_matches(['/', '-', '_', '.']);
    if start.is_empty() {
        return Ok(String::new());
    }
    branch_of(repo, start, story, untold)
}

/// Another folder of the repo can say that the key is left out.
fn keyless(pattern: &str) -> &str {
    if pattern.contains("{key") {
        KEYLESS_BRANCH
    } else {
        pattern
    }
}

/// Without the title, the key is there, because nobody would find the story again otherwise.
pub(super) fn branch_of(
    repo: &str,
    pattern: &str,
    story: &Story,
    untold: UntoldInBranch<'_>,
) -> Result<String, String> {
    let name = |pattern, title| branch_name(repo, pattern, &story.key, title, &story.kind);
    let branch = if let Some(codes) = untold.key {
        let code = untold.title.then(|| codes.of(&story.key));
        name(keyless(pattern), code.as_deref().unwrap_or(&story.title))
    } else if untold.title {
        // The pattern can have nothing but the title.
        name(pattern, "").or_else(|_| name(DEFAULT_BRANCH, ""))
    } else {
        name(pattern, &story.title)
    };
    branch.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::fixtures::story;

    /// What a lost work has left on a branch belongs to nobody else.
    #[test]
    fn a_branch_without_a_key_begins_the_same_after_a_change_of_the_title() {
        let codes = BranchCodes::default();
        let old = story("PAY-1");
        let new = Story {
            title: "Take cards".into(),
            ..old.clone()
        };
        for title in [true, false] {
            let untold = UntoldInBranch {
                title,
                key: Some(&codes),
            };
            for (pattern, expected) in [
                (DEFAULT_BRANCH, "feat"),
                ("agent/{title}", "agent"),
                ("{title}", ""),
            ] {
                let start = start_of_branches("shop/pay", pattern, &new, untold);
                assert_eq!(start.as_deref(), Ok(expected), "{pattern}");
                let branch = branch_of("shop/pay", pattern, &old, untold).expect("a branch");
                assert!(branch.starts_with(expected), "{branch}");
            }
        }
    }
}
