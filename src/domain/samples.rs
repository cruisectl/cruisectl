//! One value of every type that is saved or sent, with every variant. The guards
//! of both formats use them.

use jiff::civil::date;
use uuid::Uuid;

use super::*;
use crate::store::{Program, SavedSession};

mod contents;
mod deeds;
mod every_variant;
mod github;
mod hints;
mod pushing;
mod replies;
mod repo_check;
mod report;
mod rules;
mod secrets;
mod settling;
mod split;
mod works;

pub use contents::*;
pub use deeds::*;
pub use github::*;
pub use hints::*;
pub use pushing::*;
pub use replies::*;
pub use repo_check::*;
pub use report::*;
pub use rules::*;
pub use secrets::*;
pub use split::*;
pub use works::*;

/// Fails to compile when a variant is added. Then add it below, and also to the
/// samples of the messages and of the saved rows.
const _: fn(SessionState, Readiness, Actor, Stage) = |session, readiness, actor, stage| {
    match session {
        SessionState::Working
        | SessionState::Running { .. }
        | SessionState::Waiting(_)
        | SessionState::Limited(_)
        | SessionState::Ended(How::Stopped | How::EngineStopped | How::EngineLost)
        | SessionState::Finished
        | SessionState::Failed(_)
        | SessionState::Stalled => {}
    }
    match readiness {
        Readiness::Unknown | Readiness::Ready | Readiness::Unclear(_) | Readiness::TooBig(_) => {}
    }
    match stage {
        Stage::Sent | Stage::Finished => {}
    }
    match actor {
        Actor::Me | Actor::Engine | Actor::Agent(_) => {}
    }
};

pub fn at(second: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(second).expect("valid")
}

pub fn alex() -> Person {
    Person {
        id: "a1".into(),
        name: "Alex".into(),
    }
}

pub fn pause(until: Option<jiff::Timestamp>) -> Pause {
    Pause {
        service: "Jira".into(),
        is_shortened: until.is_some(),
        until,
    }
}

pub fn key() -> StoryKey {
    StoryKey("PAY-1".into())
}

/// The demo and the tests derive the ID of a status from its name.
pub fn status(name: &str) -> Status {
    Status {
        id: StatusId(name.to_lowercase().replace(' ', "-")),
        name: name.into(),
    }
}

pub fn column(name: &str, statuses: &[&str]) -> Column {
    Column {
        name: name.into(),
        statuses: statuses.iter().map(|name| status(name).id).collect(),
        limits: Limits::default(),
    }
}

/// Columns that each have one status of the same name.
pub fn columns(names: &[&str]) -> Vec<Column> {
    names.iter().map(|name| column(name, &[name])).collect()
}

pub fn pr_id() -> PrId {
    PrId {
        repo: "shop/pay".into(),
        number: 12,
    }
}

pub fn comment() -> Comment {
    Comment {
        author: alex(),
        from_ai: false,
        at: at(1),
        text: "Please rename this.".into(),
        place: Some("src/card.rs:3".into()),
        resolved: true,
    }
}

pub fn stories() -> Vec<Story> {
    let readiness = [
        Readiness::Unknown,
        Readiness::Ready,
        Readiness::Unclear("No goal.".into()),
        Readiness::TooBig("Split it.".into()),
    ];
    let story = |readiness| Story {
        id: IssueId("10001".into()),
        key: key(),
        title: "Pay by card".into(),
        kind: "Story".into(),
        status: status("To Do"),
        epic: Some(StoryKey("PAY-9".into())),
        sub_task_of: None,
        assignee: Some(alex()),
        points: Some(1.5),
        sprint: Some(1),
        rank: 1,
        description: "Cards".into(),
        criteria: vec!["Visa works".into()],
        comments: vec![comment()],
        readiness,
        updated: None,
        mark: None,
        on_github: None,
    };
    let marked = |(by, holds): (ReadyBy, Holds)| {
        let answer = ReadyAnswer {
            readiness: Readiness::Unclear("No goal.".into()),
            questions: vec!["Who pays?".into()],
        };
        Story {
            updated: Some(at(9)),
            mark: Some(Box::new(StoryMark {
                answer,
                by,
                at: at(8),
                is_asked: holds == Holds::Touched,
                holds,
            })),
            ..story(Readiness::Unknown)
        }
    };
    let marks = [
        (ReadyBy::Agent("Codex".into()), Holds::Yes),
        (ReadyBy::Rules, Holds::Changed),
        (ReadyBy::Me, Holds::Unsure),
        (ReadyBy::Agent("Codex".into()), Holds::Touched),
    ];
    let marks = marks.map(marked);
    // The rows of a sample never change, so later ones come at the end.
    let issue = Story {
        key: StoryKey("shop/pay#12".into()),
        on_github: Some(Box::new(IssueParts {
            labels: vec!["good first issue".into()],
            milestone: Some("Spring".into()),
            also_assigned: vec![alex()],
            is_closed: false,
        })),
        ..story(Readiness::Unknown)
    };
    let stories = readiness.map(story).into_iter().chain(marks);
    stories.chain([issue]).collect()
}

pub fn sessions() -> Vec<Session> {
    let wants = [
        Wants::Unknown,
        Wants::Permission,
        Wants::Answer,
        Wants::Login,
        Wants::Turn,
    ];
    let waiting = wants.map(|wants| {
        SessionState::Waiting(Why {
            wants,
            text: "Which one?".into(),
        })
    });
    let limited = [true, false].map(|goes_on| {
        SessionState::Limited(Limit {
            text: "It resets at 3 pm.".into(),
            goes_on,
        })
    });
    let is_over = SessionState::Waiting(Why {
        wants: Wants::GoOn,
        text: "Press Enter.".into(),
    });
    let ends = [How::Stopped, How::EngineStopped, How::EngineLost].map(SessionState::Ended);
    let others = [
        SessionState::Running { quiet_since: None },
        SessionState::Running {
            quiet_since: Some(at(4)),
        },
        SessionState::Working,
        SessionState::Finished,
        SessionState::Failed("No access.".into()),
        SessionState::Stalled,
    ];
    let session = |(account, state)| Session {
        id: Uuid::from_u128(1),
        account: Some(account),
        story: key(),
        repo: "shop/pay".into(),
        agent: "claude".into(),
        state,
        since: at(5),
        output: "Done".into(),
        notes: vec!["It got no login.".into()],
        can_resume: true,
    };
    let states = others.into_iter().chain(waiting).chain(ends);
    let states = states.chain(limited).chain([is_over]);
    let rows = states.map(|state| (account(), state));
    // The rows of a sample never change, so later ones come at the end, whatever is new
    // about them.
    let rows = rows.chain([(account_on_github(), SessionState::Finished)]);
    rows.map(session).collect()
}

/// As they are saved.
pub fn saved_sessions() -> Vec<SavedSession> {
    let agent = Program::Agent {
        agent: "claude".into(),
        story: key(),
        repo: "shop/pay".into(),
    };
    // A shell has no account, so it can't show that one of GitHub is saved.
    let program = |index: usize, of: &Session| {
        let is_shell = index % 2 == 1 && of.account == Some(account());
        if is_shell {
            Program::Shell
        } else {
            agent.clone()
        }
    };
    let saved = |(program, session): (Program, Session)| SavedSession {
        id: Uuid::from_u128(3),
        account: session.account.filter(|_| program != Program::Shell),
        conversation: (program != Program::Shell).then(|| "a1".into()),
        program,
        folder: "/home/alex/pay".into(),
        state: session.state,
        since: at(5),
        notes: vec!["It got no login.".into()],
        open_push: None,
    };
    let rows = sessions().into_iter().enumerate();
    let rows = rows.map(|(index, session)| (program(index, &session), session));
    rows.map(saved).collect()
}

pub fn shell() -> Shell {
    Shell {
        id: Uuid::from_u128(2),
        folder: "/home/alex/pay".into(),
        state: SessionState::Working,
        since: at(5),
        notes: vec!["Something still runs.".into()],
    }
}

/// Entries as the first versions wrote them.
pub fn log() -> Vec<LogEntry> {
    let entry = |actor| LogEntry {
        at: at(6),
        actor,
        what: "moved".into(),
        target: Some("PAY-1".into()),
        result: "ok".into(),
        id: None,
        stage: Stage::Finished,
        site: None,
        undoes: None,
    };
    [Actor::Me, Actor::Engine, Actor::Agent("claude".into())]
        .map(entry)
        .into()
}

/// An action that is on its way.
pub fn sent_entry() -> LogEntry {
    LogEntry {
        result: String::new(),
        id: Some(Uuid::from_u128(7)),
        stage: Stage::Sent,
        ..log()[0].clone()
    }
}

/// An action from before the account changed.
pub fn entry_elsewhere() -> LogEntry {
    LogEntry {
        site: Some("other.atlassian.net".into()),
        ..log()[0].clone()
    }
}

pub fn account() -> JiraAccount {
    JiraAccount {
        site: "example.atlassian.net".into(),
        email: "alex@example.com".into(),
        board: BoardId::Jira(7),
    }
}

/// Of a board with issues of GitHub.
pub fn account_on_github() -> JiraAccount {
    JiraAccount {
        site: "github.com".into(),
        email: "alex".into(),
        board: BoardId::of_issues(Some("shop/7")),
    }
}

pub fn sprint() -> Sprint {
    Sprint {
        id: 1,
        name: "Sprint 1".into(),
        goal: "Cards".into(),
        ends: Some(date(2026, 12, 31)),
        active: true,
    }
}

pub fn sprint_facts() -> SprintFacts {
    SprintFacts {
        id: 1,
        name: "Sprint 1".into(),
        goal: "Cards".into(),
        state: SprintState::Active,
        starts: Some(at(1)),
        ends: Some(at(2)),
        closed: Some(at(3)),
    }
}

fn text(text: &str) -> Span {
    Span {
        text: text.into(),
        ..Span::default()
    }
}

/// One block of every kind.
pub fn blocks() -> Vec<Block> {
    let styled = Span {
        text: "the docs".into(),
        bold: true,
        italic: true,
        code: true,
        strike: true,
        link: Some("https://docs.example/cards".into()),
        kind: super::SpanKind::Text,
    };
    vec![
        Block::Heading(2, vec![text("Goal")]),
        Block::Paragraph(vec![text("See "), styled]),
        Block::Item {
            depth: 1,
            marker: "•".into(),
            spans: vec![text("Visa")],
        },
        Block::Code {
            language: Some("rust".into()),
            text: "let a = 1;".into(),
        },
        Block::Quote(vec![Block::Paragraph(vec![text("Hurry")])]),
        Block::Table(vec![vec![vec![text("Card")], Vec::new()]]),
        Block::Expand {
            title: "More".into(),
            blocks: vec![Block::Rule],
        },
        Block::Panel {
            kind: "warning".into(),
            blocks: vec![Block::Rule],
        },
        Block::Rule,
        Block::Unknown("A chart".into()),
        Block::Label("[picture]".into()),
    ]
}

pub fn details() -> StoryDetails {
    let linked = |relation: &str| Linked {
        relation: relation.into(),
        key: StoryKey("PAY-2".into()),
        title: "Pay by invoice".into(),
        status: "To Do".into(),
    };
    StoryDetails {
        key: key(),
        title: "Pay by card".into(),
        author: None,
        description: blocks(),
        criteria: vec!["Visa works".into()],
        comments: vec![RichComment {
            id: "10001".into(),
            author: alex(),
            at: at(8),
            text: vec![Block::Paragraph(vec![text("Done?")])],
            audience: Some(audience()),
        }],
        older_comments: 3,
        comment_total: 4,
        comments_problem: Some("You're offline.".into()),
        subtasks: vec![linked("")],
        links: vec![linked("blocks")],
        attachments: vec![Attachment {
            name: "form.png".into(),
            size: 2048,
        }],
        url: "https://shop.example/browse/PAY-1".into(),
        closed: Closed {
            comments: Some("Customers would see it.".into()),
            time: Some("Off.".into()),
        },
        updated: Some(at(8)),
    }
}

/// An issue by each kind of author.
pub fn details_by_author() -> impl Iterator<Item = StoryDetails> {
    let all = [
        AuthorStanding::You,
        AuthorStanding::OfRepo,
        AuthorStanding::Outside,
        AuthorStanding::App,
        AuthorStanding::Gone,
        AuthorStanding::Unclear,
    ];
    all.into_iter().map(|standing| StoryDetails {
        key: StoryKey("shop/pay#12".into()),
        title: "Pay by card".into(),
        author: Some(IssueAuthor {
            person: (standing != AuthorStanding::Gone).then(alex),
            standing,
            changed_by: (standing != AuthorStanding::Unclear).then(|| vec![alex()]),
        }),
        description: Vec::new(),
        criteria: Vec::new(),
        comments: Vec::new(),
        older_comments: 0,
        comment_total: 0,
        comments_problem: None,
        subtasks: Vec::new(),
        links: Vec::new(),
        attachments: Vec::new(),
        url: "https://github.com/shop/pay/issues/12".into(),
        closed: Closed::default(),
        updated: Some(at(8)),
    })
}

pub fn audience() -> Audience {
    Audience {
        kind: AudienceKind::Group,
        id: Some("7f1a".into()),
        name: "staff".into(),
    }
}
