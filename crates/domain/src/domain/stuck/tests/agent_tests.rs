//! Agents that wait or have stopped.

use super::*;
use crate::domain::samples;
use crate::domain::work::{Hold, Need as Question, Phase, Step, Why as Cause};
use crate::domain::{Limit, OwnTaskKind, PrId, SessionState, Why};

const SECRET: &str = "Secret of the shop";

fn with_session(state: SessionState) -> Snapshot {
    Snapshot {
        sessions: vec![session("PAY-1", state, 5)],
        ..known()
    }
}

fn with_work(work: WorkView) -> Snapshot {
    Snapshot {
        works: Some(vec![work]),
        ..known()
    }
}

#[test]
fn an_agent_that_waits_or_has_stopped_is_a_reason_without_its_own_words() {
    let waiting = |wants| {
        let text = SECRET.into();
        SessionState::Waiting(Why { wants, text })
    };
    let limited = |goes_on| {
        let text = SECRET.into();
        SessionState::Limited(Limit { text, goes_on })
    };
    let you = || Some(StuckTurn::You);
    let cases = [
        (waiting(Wants::Unknown), you(), "claude asks you"),
        (waiting(Wants::Answer), you(), "claude asks you"),
        (
            waiting(Wants::Permission),
            you(),
            "claude asks for a permission",
        ),
        (waiting(Wants::Login), you(), "claude needs a login"),
        (waiting(Wants::Turn), you(), "claude is done with its turn"),
        (
            waiting(Wants::GoOn),
            you(),
            "claude waits for you after its usage limit",
        ),
        (limited(false), you(), "claude stopped at its usage limit"),
        (
            limited(true),
            Some(StuckTurn::Nobody),
            "claude waits for the end of its usage limit",
        ),
        (SessionState::Failed(SECRET.into()), you(), "claude failed"),
        (SessionState::Stalled, you(), "claude has stalled"),
        (SessionState::Finished, you(), "claude has finished"),
        (
            SessionState::Ended(How::Stopped),
            you(),
            "claude was stopped by you",
        ),
        (
            SessionState::Ended(How::EngineLost),
            you(),
            "claude ended with cruisectl",
        ),
        (SessionState::Working, None, ""),
        (SessionState::Running { quiet_since: None }, None, ""),
    ];
    for (state, turn, text) in cases {
        let s = with_session(state.clone());
        let why = why(&s);
        let Some(turn) = turn else {
            assert!(why.is_free(), "{state:?}");
            continue;
        };
        let reason = only(&why);
        assert_eq!((&reason.turn, &*reason.why.short()), (&turn, text));
        assert_eq!(reason.since, Some(at(5)));
        assert_eq!(reason.opens, StuckPlace::Session(s.sessions[0].id));
        assert!(!reason.to_string().contains(SECRET), "{state:?}");
    }
}

#[test]
fn whoever_stopped_an_agent_once_there_is_a_pull_request_was_done_with_it() {
    let mut s = with_session(SessionState::Ended(How::Stopped));
    assert_eq!(why(&s).reasons.len(), 1);
    s.prs = vec![fine()];
    assert!(why(&s).is_free());
    s.sessions[0].state = SessionState::Ended(How::EngineLost);
    assert_eq!(why(&s).reasons.len(), 1);
}

#[test]
fn only_the_newest_session_of_this_site_counts() {
    let mut s = with_session(SessionState::Stalled);
    s.sessions.push(session("PAY-1", SessionState::Working, 9));
    s.sessions.push(session("PAY-2", SessionState::Stalled, 9));
    assert!(why(&s).is_free());

    let mut s = with_session(SessionState::Stalled);
    s.sessions[0].account = Some(samples::account());
    assert!(why(&s).is_free());
    let mut elsewhere = work("PAY-1", Phase::Clean, 5);
    elsewhere.account = Some(samples::account());
    assert!(why(&with_work(elsewhere)).is_free());
}

#[test]
fn a_work_that_stands_still_says_which_kind_of_question_it_has() {
    let held = |hold| WorkView {
        hold: Some(hold),
        ..work("PAY-1", Phase::Checking, 5)
    };
    let gave_up = Hold::Needs(Question::GaveUp(SECRET.into()));
    for (hold, text) in [
        (Hold::Paused, "claude is paused"),
        (gave_up, "claude gave up"),
        (Hold::AskPush, "claude asks whether it may push"),
    ] {
        let s = with_work(held(hold));
        let why = why(&s);
        let reason = only(&why);
        assert_eq!(reason.why.short(), text);
        assert_eq!((&reason.turn, reason.since), (&StuckTurn::You, Some(at(5))));
        assert_eq!(
            reason.opens,
            StuckPlace::Work(crate::domain::work::WorkId(Uuid::from_u128(1)))
        );
    }
    for hold in samples::holds() {
        let why = why(&with_work(held(hold.clone())));
        assert_eq!(only(&why).turn, StuckTurn::You, "{hold:?}");
    }
    let trouble = WorkView {
        trouble: Some("The disk is full.".into()),
        ..held(Hold::Paused)
    };
    let why = why(&with_work(trouble));
    assert_eq!(texts(&why), ["claude can't go on: \"The disk is full\""]);
}

#[test]
fn a_work_without_a_question_waits_for_something_or_gets_on() {
    let wait = |why| {
        Some(Waiting {
            why,
            since: at(7),
            until: None,
        })
    };
    let with = |phase, wait, place| WorkView {
        wait,
        place,
        ..work("PAY-1", phase, 5)
    };
    let building = Phase::Doing(Step::Build);
    let queued = |place| with(Phase::Queued, None, place);
    let checks = "claude waits: Waits for checks that may still start";
    let cases = [
        (queued(None), 5, "claude waits to begin"),
        (queued(Some(0)), 5, "claude waits to begin"),
        (
            queued(Some(1)),
            5,
            "claude waits to begin after 1 other story",
        ),
        (
            queued(Some(2)),
            5,
            "claude waits to begin after 2 other stories",
        ),
        (
            with(Phase::Checking, None, None),
            5,
            "claude waits for GitHub",
        ),
        (
            with(Phase::Checking, wait(Cause::ChecksStarting), None),
            7,
            checks,
        ),
        (
            with(building, wait(Cause::Slot), None),
            7,
            "claude waits: Waits for a free agent",
        ),
    ];
    for (work, since, text) in cases {
        let why = why(&with_work(work));
        let reason = only(&why);
        assert_eq!(reason.why.short(), text);
        assert_eq!(
            (&reason.turn, reason.since),
            (&StuckTurn::Nobody, Some(at(since)))
        );
    }
    let clean = why(&with_work(with(Phase::Clean, None, None)));
    assert_eq!(only(&clean).turn, StuckTurn::You);
    for phase in [building, Phase::WithTeam, Phase::Merged, Phase::Dropped] {
        let why = why(&with_work(with(phase, None, None)));
        assert!(why.is_free(), "{phase:?}");
    }
}

#[test]
fn a_work_that_is_over_says_nothing_any_more() {
    let over = WorkView {
        hold: Some(Hold::Paused),
        ..work("PAY-1", Phase::Dropped, 5)
    };
    assert!(why(&with_work(over)).is_free());
}

#[test]
fn a_pull_request_has_the_work_that_made_it_and_that_of_its_story() {
    let with = |story, pr| {
        let paused = WorkView {
            hold: Some(Hold::Paused),
            pr,
            ..work("PAY-1", Phase::Checking, 5)
        };
        let s = Snapshot {
            prs: vec![Pr { story, ..fine() }],
            ..with_work(paused)
        };
        WhyStuck::of_pr(&pr_id(1), &s).reasons.len()
    };
    assert_eq!(with(None, Some(pr_id(1))), 1);
    assert_eq!(with(Some(key("PAY-1")), None), 1);
    assert_eq!(with(None, Some(pr_id(2))), 0);
    assert_eq!(with(Some(key("PAY-1")), Some(pr_id(2))), 0);
    assert_eq!(with(Some(key("PAY-2")), None), 0);
}

/// It belongs to no account of Jira, so it counts with every login.
#[test]
fn a_pull_request_has_its_work_without_a_story_on_every_site() {
    let story = OwnTaskKind::TidyUp.key(Uuid::nil());
    let paused = WorkView {
        hold: Some(Hold::Paused),
        pr: Some(pr_id(1)),
        ..work(&story.0, Phase::Checking, 5)
    };
    for account in [None, Some(samples::account())] {
        let s = Snapshot {
            account,
            prs: vec![Pr {
                story: None,
                ..fine()
            }],
            ..with_work(paused.clone())
        };
        let why = WhyStuck::of_pr(&pr_id(1), &s);
        assert_eq!(texts(&why), ["claude is paused"]);
    }
}

#[test]
fn an_agent_that_is_at_it_has_the_turn_of_the_author() {
    let conflicted = || Pr {
        merge: blocked(vec![MergeBlock::Conflict]),
        ..fine()
    };
    let turn = |s: &Snapshot| why(s).reasons.last().expect("a reason").turn.clone();
    let mut s = with_pr(conflicted());
    assert_eq!(turn(&s), StuckTurn::You);
    s.sessions = vec![session("PAY-1", SessionState::Working, 5)];
    assert_eq!(turn(&s), StuckTurn::Agent(Some("claude".into())));
    s.sessions[0].state = SessionState::Stalled;
    assert_eq!(turn(&s), StuckTurn::You);
    s.works = Some(vec![work("PAY-1", Phase::Doing(Step::Fix), 5)]);
    assert_eq!(turn(&s), StuckTurn::Agent(Some("claude".into())));
    s.works.as_mut().expect("works")[0].hold = Some(Hold::Paused);
    assert_eq!(turn(&s), StuckTurn::You);
    // Nobody lets an agent change the pull request of somebody else.
    s.prs[0].author = lena();
    assert_eq!(turn(&s), StuckTurn::Person("Lena".into()));
}

#[test]
fn nobody_waits_for_a_session_once_the_story_or_the_pull_request_is_over() {
    for state in [
        SessionState::Finished,
        SessionState::Stalled,
        SessionState::Ended(How::EngineLost),
    ] {
        let mut s = with_session(state);
        s.prs = vec![Pr {
            state: PrState::Merged(at(9)),
            ..fine()
        }];
        assert!(WhyStuck::of_pr(&pr_id(1), &s).is_free());
        // The story isn't done yet, so there can be more to do.
        assert_eq!(why(&s).reasons.len(), 1);
        s.stories[0].status = samples::status("Done");
        assert!(why(&s).is_free());
        s.prs[0].state = PrState::Open;
        assert!(WhyStuck::of_pr(&pr_id(1), &s).is_free());
        // Another story that is done changes nothing.
        s.stories[0].key = key("PAY-2");
        assert_eq!(WhyStuck::of_pr(&pr_id(1), &s).reasons.len(), 1);
    }
}

/// One story can have pull requests in several repos.
#[test]
fn an_agent_counts_only_for_the_pull_request_that_it_works_on() {
    let web = PrId {
        repo: "shop/web".into(),
        number: 4,
    };
    let conflicted = |id: &PrId| Pr {
        id: id.clone(),
        merge: blocked(vec![MergeBlock::Conflict]),
        ..fine()
    };
    let with = |s: Snapshot| Snapshot {
        prs: vec![conflicted(&pr_id(1)), conflicted(&web)],
        ..s
    };
    let turn = |s: &Snapshot, id: &PrId| {
        let of_pr = only(&WhyStuck::of_pr(id, s)).turn.clone();
        let of_story = why(s).reasons;
        let mut of_story = of_story.iter().filter(|x| x.pr.as_ref() == Some(id));
        assert_eq!(of_story.next().map(|x| &x.turn), Some(&of_pr));
        of_pr
    };
    let agent = StuckTurn::Agent(Some("claude".into()));
    let fixing = |pr, repo: &str| WorkView {
        pr,
        repo: repo.into(),
        ..work("PAY-1", Phase::Doing(Step::Fix), 5)
    };
    for s in [
        with(with_session(SessionState::Working)),
        with(with_work(fixing(Some(pr_id(1)), "shop/pay"))),
        with(with_work(fixing(None, "Shop/Pay"))),
    ] {
        assert_eq!(turn(&s, &pr_id(1)), agent);
        assert_eq!(turn(&s, &web), StuckTurn::You);
    }

    // The newest one is elsewhere, and this one still waits.
    let mut s = with(with_session(SessionState::Stalled));
    s.sessions.push(Session {
        repo: "Shop/Web".into(),
        ..session("PAY-1", SessionState::Working, 9)
    });
    assert_eq!(WhyStuck::of_pr(&pr_id(1), &s).reasons.len(), 2);
    assert_eq!(turn(&s, &web), agent);
    s.sessions[1].since = at(5);
    assert_eq!(
        turn(&s, &web),
        agent,
        "the later one of two at the same time"
    );
}
