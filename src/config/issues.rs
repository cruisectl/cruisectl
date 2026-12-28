//! Issues of GitHub as the stories, instead of Jira.

/// What a profile with such issues hears until something shows them.
pub const NOT_YET: &str =
    "cruisectl can't show issues of GitHub yet, so [issues] in your settings does nothing so far.";

/// Whose issues are the stories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuesConfig {
    /// With their owners, such as `shop/pay`. There is at least one, and each only once.
    pub repos: Vec<String>,
    /// The Project whose board is shown, with its owner and number, such as `shop/7`.
    pub project: Option<String>,
}
