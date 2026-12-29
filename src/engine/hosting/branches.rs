//! The names of branches for stories, and what they must not tell.

use std::hash::{BuildHasher, RandomState};

use crate::clean::clean;
use crate::config::DEFAULT_BRANCH;
use crate::domain::pr_text::{names_key, title_without_keys};
use crate::domain::work::other_home;
use crate::domain::{Story, StoryKey};
use crate::engine::linking::{LinkStories, service_of, story_of_branch};
use crate::git::{NameError, branch_name, up_to_key};

const TITLE: &str = "{title}";
/// Stands before the code if there is no title.
const NAMELESS: &str = "change-";
/// So many signs has the code in a name that tells nothing.
const CODE_LONG: usize = 8;
/// Behind a title, it only has to tell stories with the same one apart.
const SHORT_CODE: usize = 4;

/// Names for branches that must not tell anything. Nobody can find out the key by trying,
/// because the engine draws new numbers for them at each start.
#[derive(Clone, Default)]
pub(super) struct BranchCodes(RandomState);

impl BranchCodes {
    /// The same for this story until the engine ends, so that a start finds what the form has
    /// shown.
    fn of(&self, story: &StoryKey) -> String {
        let code = self.0.hash_one(story) & 0xffff_ffff;
        format!("{code:0CODE_LONG$x}")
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
        let its = LinkStories::of(service_of(story), [story.clone()]);
        let has_key = self.key.is_some() && story_of_branch(kept, repo, &its).is_some();
        if has_key && self.title && other_home(story, repo).is_some() {
            return Some(format!(
                "The last agent worked on the branch {}, which has the repo of the issue in its \
                 name, and everybody may be able to see this repo. Go on in a terminal, or set \
                 public_story = true in all folders of the repo.",
                clean(kept)
            ));
        }
        if has_key {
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
    let around = |name: &str| {
        let (start, rest) = name.rsplit_once(NAMELESS)?;
        let (code, end) = rest.split_at_checked(CODE_LONG)?;
        let is_code = code.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        is_code.then(|| (start.to_owned(), end.to_owned()))
    };
    around(new).is_some_and(|new| Some(new) == around(kept))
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

/// The pattern without the key, since another folder of the repo can say that it is left out.
/// What stood between it and the rest goes too, and the title stands there if nothing else
/// would name the change.
fn keyless(pattern: &str) -> String {
    let instead = if pattern.contains(TITLE) { "" } else { TITLE };
    let is_gap = |c: char| "-_.".contains(c);
    let part = |part: &str| {
        let mut part = part.to_string();
        while let Some((before, rest)) = part.split_once("{key") {
            let after = rest.split_once('}').map_or("", |(_, after)| after);
            part = if !instead.is_empty() {
                format!("{before}{instead}{after}")
            } else if after.is_empty() {
                before.trim_end_matches(is_gap).into()
            } else {
                format!("{before}{}", after.trim_start_matches(is_gap))
            };
        }
        part
    };
    let parts = pattern.split('/').map(part);
    let parts: Vec<String> = parts.filter(|part| !part.is_empty()).collect();
    parts.join("/")
}

/// Two stories can have the same title, and one can have no letter that a branch can have. So
/// a code always stands there, also behind the title.
fn keyless_name(
    repo: &str,
    pattern: &str,
    story: &Story,
    has_title: bool,
    codes: &BranchCodes,
) -> Result<String, NameError> {
    let code = codes.of(&story.key);
    let pattern = keyless(pattern);
    let name = |instead: &str, title: &str| {
        let pattern = pattern.replace(TITLE, instead);
        branch_name(repo, &pattern, &story.key, title, &story.kind)
    };
    let title = title_without_keys(&story.title, &story.key.0);
    let short = format!("{TITLE}-{}", &code[..SHORT_CODE]);
    let named = has_title.then(|| name(&short, &title));
    // "Pay 1 bill" makes `pay-1-bill`, which looks like a key.
    let tells = |name: &str| names_key(name, &story.key.0);
    let is_empty = name(&short, "");
    match named {
        Some(Ok(named)) if !tells(&named) && Some(&named) != is_empty.as_ref().ok() => Ok(named),
        _ => name(&format!("{NAMELESS}{code}"), ""),
    }
}

/// Without the title, the key or a code is there, because nobody would find the story again
/// otherwise.
pub(super) fn branch_of(
    repo: &str,
    pattern: &str,
    story: &Story,
    untold: UntoldInBranch<'_>,
) -> Result<String, String> {
    let name = |pattern, title| branch_name(repo, pattern, &story.key, title, &story.kind);
    let branch = if let Some(codes) = untold.key {
        keyless_name(repo, pattern, story, !untold.title, codes)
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

    #[test]
    fn an_agent_does_not_go_on_on_a_branch_with_the_name_of_a_private_repo() {
        let codes = BranchCodes::default();
        let untold = UntoldInBranch {
            title: true,
            key: Some(&codes),
        };
        let story = story("shop/web#12");
        let new = branch_of("shop/pay", DEFAULT_BRANCH, &story, untold);
        let why = |kept| untold.why_not(kept, "shop/pay", &story.key, &new);

        let named = why("feat/shop.web_12-cards").expect("a reason");
        assert!(named.contains("has the repo of the issue"), "{named}");
        assert_eq!(why(new.as_deref().expect("a branch")), None);
    }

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
                ("agent/{key}-{title}", "agent"),
            ] {
                let start = start_of_branches("shop/pay", pattern, &new, untold);
                assert_eq!(start.as_deref(), Ok(expected), "{pattern}");
                let branch = branch_of("shop/pay", pattern, &old, untold).expect("a branch");
                assert!(branch.starts_with(expected), "{branch}");
            }
        }
    }

    fn named(title: &str, pattern: &str, key: &str, has_title: bool) -> String {
        let codes = BranchCodes::default();
        let story = Story {
            title: title.into(),
            ..story(key)
        };
        let untold = UntoldInBranch {
            title: !has_title,
            key: Some(&codes),
        };
        let name = branch_of("shop/pay", pattern, &story, untold).expect("a branch");
        // The code is another one each time.
        let long = if name.contains("change-") {
            CODE_LONG
        } else {
            SHORT_CODE
        };
        let (start, code) = name.split_at(name.len() - long);
        assert!(code.chars().all(|c| c.is_ascii_hexdigit()), "{name}");
        start.into()
    }

    #[test]
    fn a_branch_without_a_key_has_none_from_the_title_either() {
        for (title, expected) in [
            ("Pay by card", "feat/pay-by-card-"),
            ("PAY-1: Pay by card", "feat/pay-by-card-"),
            ("Follow-up of PAY-1", "feat/follow-up-of-the-story-"),
            ("Like PAY-23", "feat/like-another-story-"),
            // These would look like a key.
            ("Pay 1 bill", "feat/change-"),
            ("Pay 23 bills", "feat/change-"),
            // Nothing would be left, and Git can't have `feat` beside `feat/card`.
            ("PAY-1", "feat/change-"),
            ("支払い", "feat/change-"),
            ("", "feat/change-"),
        ] {
            assert_eq!(named(title, DEFAULT_BRANCH, "PAY-1", true), expected);
            assert_eq!(named(title, DEFAULT_BRANCH, "PAY-1", false), "feat/change-");
        }
        let long = named(&"word ".repeat(40), DEFAULT_BRANCH, "PAY-1", true);
        assert!(long.len() <= 100 && long.ends_with("word-"), "{long}");
    }

    #[test]
    fn only_the_key_goes_from_a_pattern() {
        for (pattern, expected) in [
            ("agent/{key}-{title}", "agent/card-"),
            ("agent/{title}_{key:lower}", "agent/card-"),
            ("{key}/{title}", "card-"),
            ("team/{key}", "team/card-"),
            ("{type}/{key}/work", "feat/card-"),
        ] {
            let name = |has_title: bool| {
                let codes = BranchCodes::default();
                let story = Story {
                    title: "Card".into(),
                    ..story("PAY-1")
                };
                let untold = UntoldInBranch {
                    title: !has_title,
                    key: Some(&codes),
                };
                branch_of("shop/pay", pattern, &story, untold).expect("a branch")
            };
            assert!(name(true).starts_with(expected), "{}", name(true));
            let without = expected.replace("card-", "change-");
            assert!(name(false).starts_with(&without), "{}", name(false));
        }
    }

    /// Otherwise the second agent would go on in the work folder of the first one.
    #[test]
    fn two_stories_with_the_same_title_have_different_branches() {
        let codes = BranchCodes::default();
        for title in [true, false] {
            let untold = UntoldInBranch {
                title,
                key: Some(&codes),
            };
            let branch = |key| branch_of("shop/pay", DEFAULT_BRANCH, &story(key), untold);
            let (one, other) = (branch("PAY-1"), branch("PAY-2"));
            assert!(one.is_ok() && one != other, "{one:?}");
            assert_eq!(
                one,
                branch("PAY-1"),
                "the start finds what the form has shown"
            );
        }
    }
}
