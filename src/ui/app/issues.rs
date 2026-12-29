//! What the keys and commands can't do with issues of GitHub.

use super::App;
use crate::domain::{IssueGap, StoryService};
use crate::ui::{Cmd, ScreenId};

/// `None` if it works with an issue too.
fn gap_of(cmd: Cmd) -> Option<IssueGap> {
    match cmd {
        Cmd::RankDown | Cmd::RankUp | Cmd::ToggleSprint | Cmd::ToSprint => Some(IssueGap::Plan),
        Cmd::Edit | Cmd::Improve => Some(IssueGap::Edit),
        Cmd::NewStory | Cmd::AskAi => Some(IssueGap::Create),
        Cmd::Sprints | Cmd::Sprint(_) => Some(IssueGap::Sprints),
        Cmd::LogTime => Some(IssueGap::LoggedTime),
        Cmd::StartAgent => Some(IssueGap::Agents),
        _ => None,
    }
}

impl App {
    /// Why this can't be done because the stories are issues.
    pub(super) fn gap(&self, cmd: Cmd) -> Option<IssueGap> {
        let s = self.snapshot.as_ref()?;
        let gap = gap_of(cmd).filter(|_| s.service == StoryService::GitHub)?;
        // These keys mean something else there.
        let is_other = match cmd {
            Cmd::Edit => self.code_at_cursor().is_some(),
            Cmd::StartAgent => self.can_give_comment(),
            // Without sprints, this is about the column that is the backlog.
            Cmd::ToggleSprint | Cmd::ToSprint => !s.board.has_sprints() || s.can_plan(),
            // Works stay from a time with Jira.
            Cmd::RankDown | Cmd::RankUp => self.is_on(ScreenId::Queue) || s.can_plan(),
            _ => false,
        };
        (!is_other).then_some(gap)
    }

    /// Whether it can't be done, which the user then knows.
    pub(super) fn says_gap(&mut self, cmd: Cmd) -> bool {
        let gap = self.gap(cmd);
        if let Some(gap) = gap {
            self.messages.inform(gap.why());
        }
        gap.is_some()
    }
}
