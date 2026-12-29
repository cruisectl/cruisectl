//! What the repos lack before agents work in them.

use jiff::Timestamp;

use super::{MAIN, REPO, SHOP, ago, runs};
use crate::domain::repo_check::{
    BranchRules, LastRun, OtherChecks, RanPart, RepoCommands, RepoFacts, RepoGuides, RepoPage,
    RepoRuns, check,
};
use crate::domain::work::{SeenTests, TestsEnd};

const GUIDE: &str = "# Billing API\n\nRun `cargo test` before each commit.\n";
const OUTPUT: &str = "running 214 tests\n\
    test invoices::rounds_to_cents ... ok\n\
    test payments::reads_the_rates_of_today ... FAILED\n\
    \n\
    error: could not connect to rates.example.com:443\n\
    test result: FAILED. 213 passed; 1 failed";
const UNREAD: &str = "GitHub doesn't let you read the rules of this repo.";

pub(super) fn page_of(repo: &str, now: Timestamp) -> Option<RepoPage> {
    let (facts, last) = match repo {
        REPO => {
            let last = last_run(now);
            (billing(&last), Some(Box::new(last)))
        }
        SHOP => (shop(), None),
        _ => return None,
    };
    Some(RepoPage {
        repo: repo.into(),
        address: Some(format!("https://github.com/{repo}")),
        points: check(&facts),
        runs: RepoRuns {
            last,
            ..RepoRuns::default()
        },
    })
}

/// Its tests need a server that nobody has allowed.
fn billing(last: &LastRun) -> RepoFacts {
    RepoFacts {
        sandbox: Ok(()),
        guides: Ok(RepoGuides {
            texts: vec![GUIDE.into()],
            left_out: Vec::new(),
            for_gemini: None,
        }),
        commands: Ok(RepoCommands {
            has_setup: true,
            has_test: true,
        }),
        lock_files: Ok(vec!["Cargo.lock".into()]),
        rules: Ok(BranchRules {
            branch: MAIN.into(),
            required: vec!["build".into(), "test".into()],
            others: OtherChecks::No,
            stops_pushes: Some(true),
            stops_overwriting: Some(false),
        }),
        main_run: Ok(Some(last.in_short(false))),
    }
}

/// Nobody has prepared it for agents yet.
fn shop() -> RepoFacts {
    RepoFacts {
        sandbox: Ok(()),
        guides: Ok(RepoGuides::default()),
        commands: Ok(RepoCommands {
            has_setup: false,
            has_test: false,
        }),
        lock_files: Ok(vec!["package-lock.json".into()]),
        rules: Err(UNREAD.into()),
        main_run: Ok(None),
    }
}

fn last_run(now: Timestamp) -> LastRun {
    let at = ago(now, 60 * 20);
    let part = |command: &str, is_setup, how, seconds, output: &str| RanPart {
        seconds,
        seen: SeenTests {
            command: Some(command.into()),
            is_setup,
            how,
            output: output.into(),
            failed_at: None,
            blocked: Vec::new(),
            is_memory_open: false,
            at,
        },
    };
    let mut tests = part("cargo test", false, TestsEnd::Code(101), 94, OUTPUT);
    tests.seen.blocked = vec!["rates.example.com isn't on the list of allowed hosts".into()];
    LastRun {
        commit: runs::head(MAIN),
        at,
        setup: Some(part("cargo fetch", true, TestsEnd::Passed, 21, "")),
        tests: Some(tests),
    }
}
