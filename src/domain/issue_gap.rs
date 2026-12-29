//! What works with stories of Jira, but not with issues on GitHub.

/// Something that cruisectl can't do with an issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueGap {
    /// Into another sprint, or to another place in a list. Only a Project has these.
    Plan,
    /// By an AI. The user can edit one.
    Improve,
    /// By an AI, or from what an agent noticed. The user can write one.
    Create,
    /// To create, start and complete them.
    Sprints,
    /// GitHub has no place for it.
    LoggedTime,
    /// Everybody can write an issue in a public repo, and an agent does what it reads.
    Agents,
}

impl IssueGap {
    /// For the user, with what to do instead.
    pub fn why(self) -> &'static str {
        match self {
            Self::Plan => {
                "Issues have an order and sprints only in a Project. Add yours to the settings, \
                 under [issues]."
            }
            Self::Improve => "An AI can't rewrite issues yet. Edit it yourself with e.",
            Self::Create => {
                "An AI can't write issues yet, and notes can't become some. Write one with :new."
            }
            Self::Sprints => "cruisectl can't change sprints of GitHub. Change them on GitHub.",
            Self::LoggedTime => "GitHub can't log time on an issue. Write a comment instead.",
            Self::Agents => "cruisectl can't start agents for issues yet.",
        }
    }

    /// The same in a few words, beside the name of the command.
    pub fn in_short(self) -> &'static str {
        match self {
            Self::Plan => "only in a Project",
            Self::Sprints => "only on GitHub",
            Self::LoggedTime => "GitHub has no logged time",
            Self::Create | Self::Improve | Self::Agents => "not for issues yet",
        }
    }
}
