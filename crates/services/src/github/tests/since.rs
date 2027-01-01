//! What came to a pull request since the user last looked.

use serde_json::Value;

use super::*;
use crate::domain::{ChangeBody, Changes, PrId, Sha, Since};
use crate::github::changes::since;
use crate::github::reader::Reader;

const RANGE: &str = "/repos/shop/pay/compare/a1...b2";
const OLD: &str = "/repos/shop/pay/git/commits/a1";
const NEW: &str = "/repos/shop/pay/git/commits/b2";

async fn read(client: &Client, from: &str) -> Result<Since, Failed> {
    let pr = PrId {
        repo: "shop/pay".into(),
        number: 7,
    };
    let on = Reader::new(client.clone()).for_user();
    since(&on, &pr, &Sha(from.into()), &Sha("b2".into())).await
}

fn file(name: &str) -> Value {
    json!({
        "sha": "bbcd538c8e72b8c175046e27cc8f907076331401",
        "filename": name,
        "status": "modified",
        "additions": 2,
        "deletions": 1,
        "changes": 3,
        "patch": "@@ -1 +1,2 @@\n-old\n+new\n+more",
    })
}

fn compared(status: &str, files: usize) -> Value {
    let files = (0..files).map(|at| file(&format!("src/{at}.rs")));
    json!({"status": status, "files": files.collect::<Vec<_>>()})
}

async fn answer(status: &str, files: usize) -> Result<Since, Failed> {
    let (_fake, client) = start(alex().page(RANGE, compared(status, files))).await;
    read(&client, "a1").await
}

#[tokio::test(start_paused = true)]
async fn commits_on_top_have_their_lines() {
    let Ok(Since::Added(Changes {
        head,
        files,
        is_cut,
    })) = answer("ahead", 2).await
    else {
        panic!("no changes");
    };

    assert_eq!((head.0.as_str(), files.len(), is_cut), ("b2", 2, false));
    assert_eq!((files[0].added, files[0].removed), (2, 1));
    assert!(matches!(&files[0].body, ChangeBody::Rows(hunks) if hunks.len() == 1));
}

/// GitHub compares with the common commit then, and that would show old changes as new.
#[tokio::test(start_paused = true)]
async fn a_rewritten_branch_is_told_and_not_compared() {
    for status in ["diverged", "behind"] {
        assert_eq!(answer(status, 2).await, Ok(Since::Rewritten), "{status}");
    }
    let odd = answer("odd", 2).await;
    assert!(matches!(odd, Err(Failed::Unreadable(_))), "{odd:?}");
}

#[tokio::test(start_paused = true)]
async fn more_files_than_github_compares_are_told() {
    for (count, is_cut) in [(299, false), (300, true)] {
        let Ok(Since::Added(changes)) = answer("ahead", count).await else {
            panic!("no changes");
        };
        assert_eq!((changes.files.len(), changes.is_cut), (count, is_cut));
    }
    let (_fake, client) = start(alex().page(RANGE, json!({"status": "ahead"}))).await;
    let Ok(Since::Added(changes)) = read(&client, "a1").await else {
        panic!("no changes");
    };
    assert!(changes.is_cut, "no list isn't an empty one");
}

#[tokio::test(start_paused = true)]
async fn a_commit_that_is_gone_is_told() {
    let commit = json!({"sha": "b2"});
    let (_fake, client) = start(alex().page(NEW, commit.clone())).await;
    assert_eq!(read(&client, "a1").await, Ok(Since::Gone));

    // Both are there, but have nothing in common.
    let both = alex().page(NEW, commit.clone()).page(OLD, commit);
    let (_fake, client) = start(both).await;
    assert_eq!(read(&client, "a1").await, Ok(Since::Rewritten));

    // Without the new one, nobody knows whether the old one is gone.
    let (_fake, client) = start(alex()).await;
    assert_eq!(read(&client, "a1").await, Err(Failed::NotFound));
}

#[tokio::test(start_paused = true)]
async fn only_a_commit_gets_into_the_address() {
    let (fake, client) = start(alex()).await;
    for from in ["", "main", "../../user", "a1?x=1"] {
        let refused = read(&client, from).await;
        assert!(matches!(refused, Err(Failed::Refused(_))), "{from}");
    }
    assert_eq!(asked(&fake).len(), 0);
}
