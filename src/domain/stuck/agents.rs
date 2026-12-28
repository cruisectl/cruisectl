//! What agents say about it.

use super::{About, StuckAgent, StuckBy, StuckPlace, StuckReason, StuckTurn};
use crate::domain::numbers::StopKind;
use crate::domain::work::{Phase, WorkView};
use crate::domain::{How, Limit, Session, SessionState};

impl About<'_> {
    pub(super) fn of_agents(&self) -> Vec<StuckReason> {
        let session = self.session.and_then(|session| self.of_session(session));
        let works = self.works.iter().filter_map(|work| of_work(work));
        session.into_iter().chain(works).collect()
    }

    fn of_session(&self, session: &Session) -> Option<StuckReason> {
        let stands = match &session.state {
            SessionState::Running { .. } | SessionState::Working => return None,
            // Whoever stopped it once there is a pull request was mostly done with it.
            SessionState::Ended(How::Stopped) if !self.prs.is_empty() => return None,
            SessionState::Waiting(why) => StuckAgent::Asks(why.wants),
            SessionState::Limited(Limit { goes_on, .. }) => {
                StuckAgent::UsageLimit { goes_on: *goes_on }
            }
            SessionState::Finished => StuckAgent::Finished,
            SessionState::Failed(_) => StuckAgent::Failed,
            SessionState::Stalled => StuckAgent::Stalled,
            SessionState::Ended(how) => StuckAgent::Ended(*how),
        };
        Some(StuckReason {
            turn: turn(&stands),
            why: StuckBy::Agent {
                name: Some(session.agent.clone()),
                stands,
            },
            since: Some(session.since),
            pr: None,
            opens: StuckPlace::Session(session.id),
        })
    }
}

fn of_work(work: &WorkView) -> Option<StuckReason> {
    let mut since = work.since;
    let stands = if let Some(trouble) = &work.trouble {
        StuckAgent::Trouble(trouble.clone())
    } else if let Some(hold) = &work.hold {
        StuckAgent::Stopped(StopKind::of(hold))
    } else {
        match (work.phase, work.wait) {
            (Phase::Clean, _) => StuckAgent::IsClean,
            (Phase::Queued, _) => StuckAgent::WaitsToBegin(work.place),
            (Phase::Doing(_) | Phase::Checking, Some(wait)) => {
                since = wait.since;
                StuckAgent::Waits(wait)
            }
            (Phase::Checking, None) => StuckAgent::WaitsForGitHub,
            // It gets on, or the rest is up to the reviewers.
            (Phase::Doing(_), None) | (Phase::WithTeam | Phase::Merged | Phase::Dropped, _) => {
                return None;
            }
        }
    };
    Some(StuckReason {
        turn: turn(&stands),
        why: StuckBy::Agent {
            name: work.agent.clone(),
            stands,
        },
        since: Some(since),
        pr: work.pr.clone(),
        opens: StuckPlace::Work(work.id),
    })
}

fn turn(stands: &StuckAgent) -> StuckTurn {
    match stands {
        StuckAgent::UsageLimit { goes_on: true }
        | StuckAgent::WaitsToBegin(_)
        | StuckAgent::WaitsForGitHub
        | StuckAgent::Waits(_) => StuckTurn::Nobody,
        StuckAgent::Asks(_)
        | StuckAgent::UsageLimit { goes_on: false }
        | StuckAgent::Failed
        | StuckAgent::Stalled
        | StuckAgent::Finished
        | StuckAgent::Ended(_)
        | StuckAgent::Stopped(_)
        | StuckAgent::Trouble(_)
        | StuckAgent::IsClean => StuckTurn::You,
    }
}
