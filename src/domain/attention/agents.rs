//! When an agent needs the user, in words for a message outside of cruisectl. Others can
//! read it there, so it has no word of a story and none that an agent wrote.

use std::fmt;

use jiff::Timestamp;
use uuid::Uuid;

use super::newest_sessions;
use super::works::open_works;
use crate::clean::clean;
use crate::domain::work::{Hold, Need, Phase, WorkId, WorkView};
use crate::domain::{How, Limit, Session, SessionState, Snapshot, StoryKey, Wants};

/// Who calls the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Caller {
    Session(Uuid),
    Work(WorkId),
}

/// An agent that needs the user. The same one again is no news.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentCall {
    pub from: Caller,
    pub story: StoryKey,
    pub agent: String,
    pub why: Reason,
    pub since: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Asks,
    Turn,
    Limit,
    LimitOver,
    Failed,
    Stalled,
    Finished,
}

impl fmt::Display for AgentCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let why = match self.why {
            Reason::Asks => "asks you",
            Reason::Turn => "is done with its turn",
            Reason::Limit => "stopped at its usage limit",
            Reason::LimitOver => "waits for you after its usage limit",
            Reason::Failed => "failed",
            Reason::Stalled => "has stalled",
            Reason::Finished => "has finished",
        };
        let (story, agent) = (clean(&self.story.0), clean(&self.agent));
        write!(f, "{story}: {agent} {why}")
    }
}

/// All agents that need the user right now. They are also in "Needs you".
pub fn agent_calls(s: &Snapshot) -> Vec<AgentCall> {
    let sessions = newest_sessions(s).filter_map(|session| {
        Some(AgentCall {
            from: Caller::Session(session.id),
            story: session.story.clone(),
            agent: session.agent.clone(),
            why: reason_of_session(session)?,
            since: session.since,
        })
    });
    let works = open_works(s).filter_map(|work| {
        Some(AgentCall {
            from: Caller::Work(work.id),
            story: work.story.clone(),
            agent: work.agent.clone().unwrap_or_else(|| "an agent".into()),
            why: reason_of_work(work)?,
            since: work.since,
        })
    });
    sessions.chain(works).collect()
}

fn reason_of_session(session: &Session) -> Option<Reason> {
    match &session.state {
        SessionState::Waiting(why) => Some(match why.wants {
            Wants::Unknown | Wants::Permission | Wants::Answer | Wants::Login => Reason::Asks,
            Wants::Turn => Reason::Turn,
            Wants::GoOn => Reason::LimitOver,
        }),
        SessionState::Limited(Limit { goes_on: false, .. }) => Some(Reason::Limit),
        SessionState::Failed(_) => Some(Reason::Failed),
        SessionState::Stalled => Some(Reason::Stalled),
        SessionState::Finished => Some(Reason::Finished),
        SessionState::Running { .. }
        | SessionState::Working
        | SessionState::Limited(Limit { goes_on: true, .. })
        // Whoever stopped it or the engine knows, and what a crash has ended is told at
        // the next start.
        | SessionState::Ended(How::Stopped | How::EngineStopped | How::EngineLost) => None,
    }
}

fn reason_of_work(work: &WorkView) -> Option<Reason> {
    if work.trouble.is_some() {
        return Some(Reason::Stalled);
    }
    match &work.hold {
        // The user wanted that.
        Some(Hold::Paused | Hold::TakenOver) => None,
        Some(Hold::Needs(
            Need::UsageLimit
            | Need::PriceUnknown {
                is_limited: true, ..
            },
        )) => Some(Reason::Limit),
        Some(Hold::AskPush | Hold::Weakened(_) | Hold::Needs(_)) => Some(Reason::Asks),
        None => (work.phase == Phase::Clean).then_some(Reason::Finished),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Why;
    use crate::domain::fixtures::{at, key, session, snapshot, work};
    use crate::domain::work::Step;

    fn with_state(state: SessionState) -> Snapshot {
        Snapshot {
            sessions: vec![session("PAY-1", state, 5)],
            ..snapshot()
        }
    }

    fn texts(s: &Snapshot) -> Vec<String> {
        agent_calls(s).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn an_agent_that_needs_the_user_calls_with_the_story_and_the_reason() {
        let waiting = |wants| {
            SessionState::Waiting(Why {
                wants,
                text: "Secret of the shop?".into(),
            })
        };
        let limited = |goes_on| {
            SessionState::Limited(Limit {
                text: "Secret".into(),
                goes_on,
            })
        };
        let asks = Some("PAY-1: claude asks you");
        let cases = [
            (waiting(Wants::Unknown), asks),
            (waiting(Wants::Permission), asks),
            (waiting(Wants::Answer), asks),
            (waiting(Wants::Login), asks),
            (
                waiting(Wants::Turn),
                Some("PAY-1: claude is done with its turn"),
            ),
            (
                waiting(Wants::GoOn),
                Some("PAY-1: claude waits for you after its usage limit"),
            ),
            (
                limited(false),
                Some("PAY-1: claude stopped at its usage limit"),
            ),
            (limited(true), None),
            (
                SessionState::Failed("Secret".into()),
                Some("PAY-1: claude failed"),
            ),
            (SessionState::Stalled, Some("PAY-1: claude has stalled")),
            (SessionState::Finished, Some("PAY-1: claude has finished")),
            (SessionState::Working, None),
            (
                SessionState::Running {
                    quiet_since: Some(at(1)),
                },
                None,
            ),
            (SessionState::Ended(How::Stopped), None),
            (SessionState::Ended(How::EngineStopped), None),
            (SessionState::Ended(How::EngineLost), None),
        ];
        for (state, expected) in cases {
            let calls = texts(&with_state(state.clone()));
            assert_eq!(calls, Vec::from_iter(expected), "{state:?}");
        }
    }

    #[test]
    fn whoever_calls_is_in_needs_you() {
        for session in crate::domain::samples::sessions() {
            let state = session.state;
            let s = with_state(state.clone());
            let is_there = !crate::domain::work_list(&s).needs_you.is_empty();
            assert!(is_there || agent_calls(&s).is_empty(), "{state:?}");
        }
    }

    #[test]
    fn an_agent_that_works_by_itself_calls_too() {
        let unpriced = |is_limited| {
            let (step, why) = (Step::Build, "Secret".into());
            Some(Hold::Needs(Need::PriceUnknown {
                step,
                why,
                is_limited,
            }))
        };
        let cases = [
            (Phase::Clean, None, Some("has finished")),
            (Phase::Checking, None, None),
            (Phase::Checking, Some(Hold::Paused), None),
            (Phase::Checking, Some(Hold::TakenOver), None),
            (Phase::Checking, Some(Hold::AskPush), Some("asks you")),
            (
                Phase::Checking,
                Some(Hold::Weakened(Vec::new())),
                Some("asks you"),
            ),
            (
                Phase::Checking,
                Some(Hold::Needs(Need::NotChecked("Secret".into()))),
                Some("asks you"),
            ),
            (
                Phase::Checking,
                Some(Hold::Needs(Need::UsageLimit)),
                Some("stopped at its usage limit"),
            ),
            (
                Phase::Checking,
                unpriced(true),
                Some("stopped at its usage limit"),
            ),
            (Phase::Checking, unpriced(false), Some("asks you")),
            (Phase::Merged, Some(Hold::AskPush), None),
        ];
        for (phase, hold, expected) in cases {
            let work = WorkView {
                hold: hold.clone(),
                agent: Some("claude".into()),
                ..work("PAY-1", phase, 5)
            };
            let s = Snapshot {
                works: Some(vec![work]),
                ..snapshot()
            };
            let expected = expected.map(|why| format!("PAY-1: claude {why}"));
            assert_eq!(texts(&s), Vec::from_iter(expected), "{phase:?} {hold:?}");
        }
        let stuck = WorkView {
            trouble: Some("Secret".into()),
            agent: None,
            ..work("PAY-1", Phase::Checking, 5)
        };
        let s = Snapshot {
            works: Some(vec![stuck]),
            ..snapshot()
        };
        assert_eq!(texts(&s), ["PAY-1: an agent has stalled"]);
    }

    #[test]
    fn hidden_signs_do_not_get_into_a_message() {
        let mut s = with_state(SessionState::Stalled);
        s.sessions[0].story = key("PAY-1\u{202e}\n");
        s.sessions[0].agent = "cla\u{1b}[31mude".into();
        let texts = texts(&s);
        assert!(
            !texts[0].contains(|c: char| c.is_control() || c == '\u{202e}'),
            "{texts:?}"
        );
    }
}
