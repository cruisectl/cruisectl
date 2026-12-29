//! The check of a repo, with every variant.

use super::{at, sha};
use crate::domain::repo_check::{
    LastRun, RanPart, RepoNeed, RepoPage, RepoPoint, RepoPointState, RepoRequest, RepoRuns,
    RepoWay, RunsNow,
};
use crate::domain::work::{SeenTests, TestsEnd};

/// Fails to compile when a variant is added. Then add it below.
const _: fn(RepoNeed, RepoPointState, RepoWay, RepoRequest) = |need, state, way, request| {
    match need {
        RepoNeed::Sandbox
        | RepoNeed::Guide
        | RepoNeed::Setup
        | RepoNeed::Tests
        | RepoNeed::MainRun
        | RepoNeed::RequiredChecks
        | RepoNeed::Protection => {}
    }
    match state {
        RepoPointState::Fine
        | RepoPointState::Gap
        | RepoPointState::Hint
        | RepoPointState::NotRead(_)
        | RepoPointState::NotRun
        | RepoPointState::Old => {}
    }
    match way {
        RepoWay::Setting(_) | RepoWay::NewFile(_) | RepoWay::RulesPage | RepoWay::RunTests => {}
    }
    match request {
        RepoRequest::RunTests(_) | RepoRequest::StopTests(_) | RepoRequest::LookAgain(_) => {}
    }
};

const REPO: &str = "shop/pay";

pub fn repo_requests() -> [RepoRequest; 3] {
    [
        RepoRequest::RunTests(REPO.into()),
        RepoRequest::StopTests(REPO.into()),
        RepoRequest::LookAgain(REPO.into()),
    ]
}

pub fn last_run() -> LastRun {
    let part = |command: &str, is_setup, how| RanPart {
        seconds: 95,
        seen: SeenTests {
            command: Some(command.into()),
            is_setup,
            how,
            output: "1 failed".into(),
            failed_at: Some(0),
            blocked: vec!["example.com".into()],
            is_memory_open: false,
            at: at(9),
        },
    };
    LastRun {
        commit: sha(),
        at: at(9),
        setup: Some(part("npm ci", true, TestsEnd::Passed)),
        tests: Some(part("npm test", false, TestsEnd::Code(1))),
    }
}

pub fn repo_page() -> RepoPage {
    let point = |what, state, way| RepoPoint {
        what,
        state,
        why: "Agents read it first.".into(),
        help: Some("Write a short one.".into()),
        way,
    };
    let setting = RepoWay::Setting("test = \"npm test\"".into());
    let file = RepoWay::NewFile("AGENTS.md".into());
    let not_read = RepoPointState::NotRead("GitHub is away.".into());
    RepoPage {
        repo: REPO.into(),
        address: Some("https://github.com/shop/pay".into()),
        points: vec![
            RepoPoint {
                help: None,
                ..point(RepoNeed::Sandbox, RepoPointState::Fine, None)
            },
            point(RepoNeed::Guide, RepoPointState::Gap, Some(file)),
            point(RepoNeed::Setup, RepoPointState::Hint, None),
            point(RepoNeed::Tests, RepoPointState::Gap, Some(setting)),
            point(
                RepoNeed::MainRun,
                RepoPointState::NotRun,
                Some(RepoWay::RunTests),
            ),
            point(RepoNeed::MainRun, RepoPointState::Old, None),
            point(RepoNeed::RequiredChecks, not_read, None),
            point(
                RepoNeed::Protection,
                RepoPointState::Gap,
                Some(RepoWay::RulesPage),
            ),
        ],
        runs: RepoRuns {
            now: Some(RunsNow {
                repo: "shop/web".into(),
                since: at(8),
            }),
            last: Some(Box::new(last_run())),
            problem: Some("GitHub is away.".into()),
        },
    }
}
