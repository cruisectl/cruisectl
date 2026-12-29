//! What a work may tell about its story where others can read it: in the name of its branch, in
//! its commits and in its pull request.

use crate::domain::StoryKey;

/// What everybody who can read the repo of a work may read there about its story.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Telling {
    All,
    /// The story is an issue that they can read anyway. What stands beside it stays here, such as
    /// the titles of issues in other repos and what the user has told the agent.
    Issue,
    /// Only the key, since a story of Jira is for the team alone.
    Key,
    /// Not even the key: it has the name of another repo, which can be a private one.
    Nothing,
}

impl Telling {
    /// `may_tell` if the repo is surely a private one, or if the user lets everybody read about
    /// its stories. `is_home_public` if everybody can surely read [`other_home`].
    pub fn of(story: &StoryKey, repo: &str, may_tell: bool, is_home_public: bool) -> Self {
        if may_tell {
            return Self::All;
        }
        match (story.issue(), other_home(story, repo)) {
            (None, _) => Self::Key,
            (Some(_), Some(_)) if !is_home_public => Self::Nothing,
            (Some(_), _) => Self::Issue,
        }
    }

    pub fn has_title(self) -> bool {
        matches!(self, Self::All | Self::Issue)
    }

    pub fn has_key(self) -> bool {
        self != Self::Nothing
    }
}

/// The repo of an issue, if a work for it changes another one.
pub fn other_home<'a>(story: &'a StoryKey, repo: &str) -> Option<&'a str> {
    let (home, _) = story.issue()?;
    (!home.eq_ignore_ascii_case(repo)).then_some(home)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn telling(story: &str, may_tell: bool, is_home_public: bool) -> Telling {
        Telling::of(
            &StoryKey(story.into()),
            "shop/web",
            may_tell,
            is_home_public,
        )
    }

    #[test]
    fn a_public_repo_tells_of_its_own_issues() {
        for story in ["shop/web#12", "Shop/Web#12"] {
            assert_eq!(telling(story, false, false), Telling::Issue);
        }
    }

    #[test]
    fn it_tells_of_an_issue_in_another_repo_only_if_everybody_can_read_it() {
        assert_eq!(telling("shop/api#12", false, true), Telling::Issue);
        assert_eq!(telling("shop/api#12", false, false), Telling::Nothing);
    }

    #[test]
    fn a_story_of_jira_has_nothing_but_its_key_there() {
        for is_home_public in [false, true] {
            assert_eq!(telling("PAY-12", false, is_home_public), Telling::Key);
        }
    }

    #[test]
    fn where_the_user_allows_it_a_work_tells_all() {
        for story in ["PAY-12", "shop/web#12", "shop/api#12"] {
            assert_eq!(telling(story, true, false), Telling::All);
        }
    }
}
