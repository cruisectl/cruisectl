//! A report with every variant of what it can have.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::{at, key, pr_id, sha};
use crate::domain::Verdict;
use crate::domain::report::{
    AgentTime, Day, Done, Facts, Hours, HoursSource, Item, Missing, Period, Place, PrNames, Report,
    Source, StoryLine, To, Unread, Who,
};
use crate::domain::slides::{DemoMaterial, DemoStory, PrLine, StoryState};

const REPO: &str = "shop/pay";

/// Fails to compile when a variant is added. Then add it below.
const _: fn(Who, Done, To, Place, Source, Day, HoursSource, Missing) =
    |who, done, to, place, source, day, hours, missing| {
        match who {
            Who::Me | Who::Agent(_) | Who::With(_) => {}
        }
        match done {
            Done::Moved(_)
            | Done::Committed { .. }
            | Done::Opened { .. }
            | Done::Merged { .. }
            | Done::Reviewed { .. }
            | Done::Answered(_)
            | Done::Deployed { .. } => {}
        }
        match to {
            To::Status(_) | To::Column { .. } => {}
        }
        match place {
            Place::Story | Place::Pr(_) => {}
        }
        match source {
            Source::Log | Source::Service => {}
        }
        match day {
            Day::At(_) | Day::On(_) => {}
        }
        match hours {
            HoursSource::Jira | HoursSource::Typed | HoursSource::Unclear => {}
        }
        match missing {
            Missing::Stories
            | Missing::Moves
            | Missing::Commits
            | Missing::PullRequests
            | Missing::Reviews
            | Missing::Answers
            | Missing::Deployments
            | Missing::Hours
            | Missing::Criteria
            | Missing::Finished
            | Missing::Something
            | Missing::WhoDidIt
            | Missing::RunningTime => {}
        }
    };

pub fn report() -> Report {
    let days = Period::of_days(date(1970, 1, 1), date(1970, 1, 2), &TimeZone::UTC);
    let title = || "Add card form".to_string();
    let done = [
        Done::Moved(To::Status("Done".into())),
        Done::Moved(To::Column {
            name: "Done".into(),
            statuses: vec!["Closed".into()],
        }),
        Done::Committed {
            repo: REPO.into(),
            sha: sha(),
            title: title(),
        },
        Done::Opened {
            pr: pr_id(),
            title: title(),
        },
        Done::Merged {
            pr: pr_id(),
            title: title(),
        },
        Done::Reviewed {
            pr: pr_id(),
            title: title(),
            verdict: Verdict::Approved,
        },
        Done::Answered(Place::Story),
        Done::Answered(Place::Pr(pr_id())),
        Done::Deployed {
            repo: REPO.into(),
            run: 7,
            environments: vec!["production".into()],
        },
    ];
    let who = [
        Who::Me,
        Who::Agent("claude".into()),
        Who::With("claude".into()),
    ];
    let source = [Source::Log, Source::Service];
    let rest = who.into_iter().cycle().zip(source.into_iter().cycle());
    let items = done
        .into_iter()
        .zip(rest)
        .map(|(done, (who, source))| Item {
            at: Some(at(5)),
            who,
            story: Some(key()),
            done,
            link: Some("https://example.com/1".into()),
            source,
        });
    let hours = |day, source| Hours {
        story: key(),
        day,
        minutes: 90,
        source,
    };
    let facts = Facts {
        stories: vec![StoryLine {
            key: key(),
            title: Some("Pay by card".into()),
            link: Some("https://example.com/2".into()),
        }],
        items: items.collect(),
        undone: Vec::new(),
        hours: vec![
            hours(Day::At(at(5)), HoursSource::Jira),
            hours(Day::On(date(1970, 1, 2)), HoursSource::Typed),
            hours(Day::On(date(1970, 1, 3)), HoursSource::Unclear),
        ],
        agent_time: vec![AgentTime {
            story: key(),
            agent: "claude".into(),
            at: at(5),
            seconds: 60,
        }],
        unread: unread(),
        names: vec![PrNames {
            pr: pr_id(),
            commits: vec![sha()],
            keys: vec![key()],
            sure: Vec::new(),
            is_whole: true,
        }],
    };
    Report {
        period: days.expect("two days"),
        facts,
    }
}

fn unread() -> Vec<Unread> {
    let missing = [
        Missing::Stories,
        Missing::Moves,
        Missing::Commits,
        Missing::PullRequests,
        Missing::Reviews,
        Missing::Answers,
        Missing::Deployments,
        Missing::Hours,
        Missing::Something,
        Missing::WhoDidIt,
        Missing::RunningTime,
    ];
    let unread = missing.map(|what| Unread {
        what,
        place: Some(REPO.into()),
        why: "GitHub didn't answer.".into(),
    });
    unread.into()
}

/// Fails to compile when a variant is added. Then add it below.
const _: fn(StoryState) = |state| match state {
    StoryState::Done | StoryState::Open | StoryState::Unknown => {}
};

/// A story in every state.
pub fn demo_material() -> DemoMaterial {
    let states = [StoryState::Done, StoryState::Open, StoryState::Unknown];
    let story = |state| DemoStory {
        story: StoryLine {
            key: key(),
            title: Some("Add card form".into()),
            link: Some("https://shop.atlassian.net/browse/PAY-142".into()),
        },
        kind: "Story".into(),
        points: Some(3.0),
        criteria: vec!["The form shows the logo of the card".into()],
        epic: Some("Payments".into()),
        prs: vec![PrLine {
            pr: pr_id(),
            link: Some("https://github.com/shop/pay/pull/88".into()),
        }],
        by_agent: true,
        state,
    };
    DemoMaterial {
        title: "Sprint 42".into(),
        goal: Some("Pay by card".into()),
        stories: states.map(story).into(),
        unread: vec![Unread {
            what: Missing::Criteria,
            place: Some("PAY-142".into()),
            why: "Jira didn't answer in time.".into(),
        }],
    }
}
