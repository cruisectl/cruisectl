//! What Alex did on GitHub since the sprint began, and what agents did for them.

use std::ops::Range;

use jiff::Timestamp;

use super::{REPO, ago, key, pr_id};
use crate::domain::report::{AgentTime, Done, Facts, Item, Source, Who};
use crate::domain::{PrIssues, Sha, Verdict};
use crate::ports::{ActivePr, GitHubActivity, MergedPr, MergedPrs};

const DAY: i64 = 24 * 60;

const CLAUDE: &str = "claude";
const COPILOT: &str = "copilot";

/// The number, the title, the branch and the story.
const PRS: [(u32, &str, &str, u32); 6] = [
    (
        79,
        "Show the currency in the invoice list",
        "invoice-currency",
        0,
    ),
    (80, "Clean up old jobs", "PAY-130-clean-up-old-jobs", 130),
    (
        83,
        "Add audit log endpoint",
        "PAY-133-audit-log-endpoint",
        133,
    ),
    (
        85,
        "Rename export columns",
        "PAY-139-rename-export-columns",
        139,
    ),
    (88, "Retry failed webhooks", "PAY-142-retry-webhooks", 142),
    (90, "Fix date parsing", "PAY-148-fix-date-parsing", 148),
];
/// Minutes ago, the pull request, the commit, its title, and the agent.
const COMMITS: [(i64, u32, &str, &str, Option<&str>); 6] = [
    (
        7 * DAY,
        83,
        "3d9b60f2c8a1475e92d0b7f6134ac85e0d27f91b",
        "Store who changed an invoice",
        None,
    ),
    (
        6 * DAY + 45,
        83,
        "a81f5c3e07d94b26f8130ec7529bd64a1fe0738c",
        "Let admins read the audit log",
        None,
    ),
    (
        DAY + 150,
        85,
        "5c02e7a94d1b38f60a7de2198fb3c4560e9172ad",
        "Name the columns like the fields of the API",
        None,
    ),
    (
        2 * DAY - 90,
        88,
        "e94b1a7d30c852f6b7de0419a3f86c25d017eb48",
        "Retry a webhook up to 5 times",
        Some(CLAUDE),
    ),
    (
        55,
        88,
        "17d3f08be6a2495c81b0c7e4f92d5a3608eb714f",
        "Wait longer after each failure",
        Some(CLAUDE),
    ),
    (
        20,
        90,
        "b2c6e90f7143ad85de02f91b56c8730a4ef1d297",
        "Read dates in the time zone of the customer",
        Some(COPILOT),
    ),
];
/// Minutes ago, the pull request, and the agent.
const OPENED: [(i64, u32, Option<&str>); 4] = [
    (6 * DAY + 30, 83, None),
    (DAY + 100, 85, None),
    (35, 88, None),
    (15, 90, Some(COPILOT)),
];
/// Minutes ago, and the pull request.
const MERGED: [(i64, u32); 2] = [(8 * DAY, 79), (5 * DAY - 60, 80)];
/// Minutes ago, the story, the agent, and the minutes it ran.
const RAN: [(i64, u32, &str, u64); 3] = [
    (2 * DAY - 60, 142, CLAUDE, 48),
    (75, 142, CLAUDE, 26),
    (40, 148, COPILOT, 27),
];

/// Without what somebody does in the demo itself.
pub(in crate::demo) fn activity(now: Timestamp) -> GitHubActivity {
    let item = |minutes: i64, agent: Option<&str>, done: Done| Item {
        at: Some(ago(now, minutes)),
        who: agent.map_or(Who::Me, |agent| Who::Agent(agent.into())),
        story: None,
        done,
        link: None,
        source: Source::Service,
    };
    let commits = COMMITS.map(|(minutes, _, sha, title, agent)| {
        let done = Done::Committed {
            repo: REPO.into(),
            sha: Sha(sha.into()),
            title: title.into(),
        };
        item(minutes, agent, done)
    });
    let opened = OPENED.map(|(minutes, number, agent)| {
        let (pr, title) = (pr_id(number), title(number));
        item(minutes, agent, Done::Opened { pr, title })
    });
    let merged = Done::Merged {
        pr: pr_id(79),
        title: title(79),
    };
    let reviewed = Done::Reviewed {
        pr: pr_id(80),
        title: title(80),
        verdict: Verdict::Approved,
    };
    let others = [
        item(MERGED[0].0, None, merged),
        item(5 * DAY, None, reviewed),
    ];
    let ran = RAN.map(|(minutes, story, agent, ran)| AgentTime {
        story: key(story),
        agent: agent.into(),
        at: ago(now, minutes),
        seconds: ran * 60,
    });
    GitHubActivity {
        facts: Facts {
            items: commits.into_iter().chain(opened).chain(others).collect(),
            // Only our own log can know this, and that of a demo starts empty.
            agent_time: ran.into(),
            ..Facts::default()
        },
        prs: PRS.map(active).into(),
    }
}

/// Two of them, one by Alex and one by a colleague.
pub(in crate::demo) fn merged(now: Timestamp, time: &Range<Timestamp>) -> MergedPrs {
    let merged = MERGED.iter();
    let merged = merged.filter(|(minutes, _)| time.contains(&ago(now, *minutes)));
    let prs = merged.filter_map(|(_, number)| PRS.iter().find(|(pr, ..)| pr == number));
    MergedPrs {
        prs: prs
            .map(|pr| MergedPr {
                pr: active(*pr),
                url: format!("https://github.com/{REPO}/pull/{}", pr.0),
            })
            .collect(),
        unread: Vec::new(),
    }
}

fn title(number: u32) -> String {
    let mut prs = PRS.iter().filter(|(pr, ..)| *pr == number);
    prs.next().map_or("", |(_, title, ..)| title).into()
}

fn active((number, title, branch, story): (u32, &str, &str, u32)) -> ActivePr {
    let commits = COMMITS.iter().filter(|(_, pr, ..)| *pr == number);
    ActivePr {
        id: pr_id(number),
        title: title.into(),
        branch: branch.into(),
        names: (story > 0).then(|| key(story)).into_iter().collect(),
        issues: PrIssues::default(),
        commits: commits.map(|(_, _, sha, ..)| Sha((*sha).into())).collect(),
    }
}
