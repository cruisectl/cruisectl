//! What works with stories of Jira, but not with issues on GitHub.

/// Something that cruisectl can't do with an issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueGap {
    /// Into another column or sprint, or to another place in a list.
    Move,
    Edit,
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
            Self::Move => "cruisectl can't move issues yet. Move this one on GitHub.",
            Self::Edit => "cruisectl can't edit issues yet. Edit this one on GitHub.",
            Self::Create => "cruisectl can't create issues yet. Create it on GitHub.",
            Self::Sprints => "cruisectl can't change sprints of GitHub. Change them on GitHub.",
            Self::LoggedTime => "GitHub can't log time on an issue. Write a comment instead.",
            Self::Agents => "cruisectl can't start agents for issues yet.",
        }
    }

    /// The same in a few words, beside the name of the command.
    pub fn in_short(self) -> &'static str {
        match self {
            Self::Move | Self::Edit | Self::Create | Self::Sprints => "only on GitHub",
            Self::LoggedTime => "GitHub has no logged time",
            Self::Agents => "not for issues yet",
        }
    }
}
