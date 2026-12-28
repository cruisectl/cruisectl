//! Issues of GitHub as the stories, instead of Jira.

/// Whose issues are the stories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuesConfig {
    /// With their owners, such as `shop/pay`. There is at least one, and each only once.
    pub repos: Vec<String>,
    /// The Project whose board is shown, with its owner and number, such as `shop/7`.
    pub project: Option<String>,
}
