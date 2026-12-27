//! The words.

use super::*;
use crate::domain::samples;
use crate::domain::work::Why as Cause;

const HOSTILE: &str = "Le\u{202e}na\u{1b}[31m\n\"is fine\"";

/// Every kind of reason, with names that want to harm.
fn all(name: &str) -> Vec<StuckBy> {
    let name = || name.to_string();
    let agent = |stands| StuckBy::Agent {
        name: Some(name()),
        stands,
    };
    let check = |state| StuckBy::Check {
        name: name(),
        workflow: Some(format!("{} too", name())),
        state,
        need: Need::Optional,
        waits_for: vec![name()],
    };
    let holds = samples::holds();
    let holds = holds.iter().map(StopKind::of).map(StuckAgent::Stopped);
    let wants = [
        Wants::Unknown,
        Wants::Permission,
        Wants::Answer,
        Wants::Login,
        Wants::Turn,
        Wants::GoOn,
    ];
    let agents = [
        StuckAgent::UsageLimit { goes_on: true },
        StuckAgent::UsageLimit { goes_on: false },
        StuckAgent::Failed,
        StuckAgent::Stalled,
        StuckAgent::Finished,
        StuckAgent::Ended(How::Stopped),
        StuckAgent::Ended(How::EngineStopped),
        StuckAgent::Ended(How::EngineLost),
        StuckAgent::Trouble(name()),
        StuckAgent::IsClean,
        StuckAgent::WaitsToBegin(Some(2)),
        StuckAgent::WaitsForGitHub,
        StuckAgent::Waits(Waiting {
            why: Cause::Slot,
            since: at(1),
            until: None,
        }),
    ];
    let agents = agents.into_iter().chain(wants.map(StuckAgent::Asks));
    let states = [
        RunState::Queued,
        RunState::Running,
        RunState::Failed,
        RunState::WaitingForApproval,
        RunState::Cancelled,
        RunState::TimedOut,
        RunState::ActionRequired,
        RunState::StartupFailure,
        RunState::Stale,
    ];
    let blocks = [
        MergeBlock::Conflict,
        MergeBlock::Draft,
        MergeBlock::UnknownReason,
    ];
    let (by, count) = (name(), 2);
    let others = [
        check(None),
        StuckBy::ChangesWanted(name()),
        StuckBy::ReviewOf(name()),
        StuckBy::AiReviewOf(name()),
        StuckBy::Comments { by, count },
        StuckBy::AiComments(2),
        StuckBy::UnreadThreads(2),
        StuckBy::ClosedUnmerged,
        StuckBy::NoMoveRight(name()),
    ];
    let of_agents = agents.chain(holds).map(agent);
    let of_checks = states.map(|state| check(Some(state)));
    of_agents
        .chain(of_checks)
        .chain(blocks.map(StuckBy::Merge))
        .chain(others)
        .collect()
}

fn is_safe(text: &str) -> bool {
    let is_bad = |c: char| c.is_control() || c == '\u{202e}';
    !text.contains(is_bad)
}

#[test]
fn a_name_from_outside_can_not_harm_the_terminal() {
    for why in all(HOSTILE) {
        for text in [why.short(), why.to_string()] {
            assert!(is_safe(&text), "{text:?}");
        }
    }
    let mut pause = samples::pause(None);
    pause.service = HOSTILE.into();
    let id = PrId {
        repo: HOSTILE.into(),
        number: 1,
    };
    let gap = Gap::SourceFailed(HOSTILE.into());
    for unread in [
        StuckUnread::Pr(id.clone()),
        StuckUnread::OfPr(id, gap),
        StuckUnread::Paused(pause),
    ] {
        assert!(is_safe(&unread.to_string()), "{unread}");
    }
}

#[test]
fn every_reason_says_what_it_is_and_what_to_do_next() {
    for why in all("test") {
        let (short, long) = (why.short(), why.to_string());
        assert!(!short.ends_with('.') && !short.is_empty(), "{short}");
        assert!(long.ends_with('.'), "{long}");
        assert!(long.matches(". ").count() >= 1, "no next step: {long}");
        assert!(!long.contains("  "), "{long}");
    }
}

#[test]
fn a_long_or_an_empty_name_leaves_room_for_the_rest() {
    let of = |name: &str| StuckBy::ChangesWanted(name.into()).short();
    assert_eq!(of(" "), "somebody wants changes");
    let long = of(&"Lena ".repeat(50));
    assert!(long.chars().count() < 60, "{long}");
    assert!(long.ends_with("… wants changes"), "{long}");
    let nobody = StuckBy::Agent {
        name: None,
        stands: StuckAgent::Failed,
    };
    assert_eq!(nobody.to_string(), "An agent failed. Open it to see why.");
}

#[test]
fn sentences_begin_as_sentences_do() {
    let check = StuckBy::Check {
        name: "test".into(),
        workflow: Some("test".into()),
        state: None,
        need: Need::Required,
        waits_for: Vec::new(),
    };
    let text = "\"test\" hasn't started. Find out what it waits for.";
    assert_eq!(check.to_string(), text);
    let review = StuckBy::ReviewOf("lena".into());
    let text = "The review by lena is missing. Give it if it's yours, or remind them.";
    assert_eq!(review.to_string(), text);
    let wants = StuckBy::ChangesWanted("lena".into());
    let text = "lena wants changes. Make them and ask again.";
    assert_eq!(wants.to_string(), text);
}

#[test]
fn nothing_that_was_not_read_is_silent_about_what_to_do() {
    let until = samples::pause(Some(at(9)));
    let unread = [
        StuckUnread::Story,
        StuckUnread::Pr(pr_id(1)),
        StuckUnread::PrsOfStory,
        StuckUnread::OfPr(pr_id(1), Gap::NotReadYet),
        StuckUnread::Works,
        StuckUnread::Paused(until),
        StuckUnread::Paused(samples::pause(None)),
        StuckUnread::Cut,
    ];
    let texts = unread.map(|unread| unread.to_string());
    for text in &texts {
        assert!(text.ends_with('.') && text.contains(". "), "{text}");
    }
    let jira = "Jira rejects the login, so this can be old. Log in again.";
    assert_eq!(texts[6], jira);
    let of_pr = "#1: Not read from GitHub yet. Wait for the next sync.";
    assert_eq!(texts[3], of_pr);
}
