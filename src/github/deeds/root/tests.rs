use serde_json::{Value, json};

use super::{ROOT, read};
use crate::domain::{DevContainer, RepoRoot};
use crate::github::error::Failed;
use crate::github::fake::{Data, Reply};
use crate::github::reader::Reader;
use crate::github::tests::start;

fn repo() -> Value {
    json!({
        "defaultBranchRef": {"name": "trunk"},
        "root": {"entries": [
            {"name": "src", "type": "tree"},
            {"name": "package-lock.json", "type": "blob"},
            {"name": "uv.lock", "type": "tree"},
            {"name": "vendor", "type": "commit"},
        ]},
        "inFolder": null,
        "inRoot": null,
    })
}

async fn answered(reply: Reply) -> Result<RepoRoot, Failed> {
    let data = Data::default().person("ghp_made-up-by-alex", 101, "alex");
    let (_fake, client) = start(data.query("RepoRoot", reply)).await;
    read(&Reader::new(client.for_user()), "shop/pay").await
}

async fn root(repo: &Value) -> Result<RepoRoot, Failed> {
    answered(Reply::graph(&json!({"repository": repo}), &[])).await
}

fn container(path: &str, text: Option<&str>) -> DevContainer {
    DevContainer {
        path: path.into(),
        text: text.map(Into::into),
    }
}

#[tokio::test(start_paused = true)]
async fn the_files_in_the_root_are_read_without_folders() {
    let root = root(&repo()).await.expect("an answer");
    assert_eq!(root.files, ["package-lock.json"]);
    assert_eq!(root.devcontainer, None);
}

/// Whoever opens a pull request could write anything there.
#[test]
fn a_command_from_another_branch_is_never_read() {
    let read = ROOT.matches("expression:").count();
    assert_eq!(ROOT.matches("expression: \"HEAD:").count(), read);
}

#[tokio::test(start_paused = true)]
async fn the_settings_for_a_container_are_found_in_both_places() {
    let (first, second) = (".devcontainer/devcontainer.json", ".devcontainer.json");
    let blob = |text: &str| json!({"text": text, "isTruncated": false});
    let mut repo = repo();
    repo["inRoot"] = blob("{}");
    let found = root(&repo).await.expect("an answer").devcontainer;
    assert_eq!(found, Some(container(second, Some("{}"))));

    repo["inFolder"] = blob("{ }");
    let found = root(&repo).await.expect("an answer").devcontainer;
    assert_eq!(found, Some(container(first, Some("{ }"))));

    // Only a part of it could be another command.
    for part in [
        json!({"text": "{ }", "isTruncated": true}),
        json!({"text": null, "isTruncated": false}),
    ] {
        repo["inFolder"] = part;
        let found = root(&repo).await.expect("an answer").devcontainer;
        assert_eq!(found, Some(container(first, None)));
    }
    repo["inFolder"] = json!({});
    let found = root(&repo).await.expect("an answer").devcontainer;
    assert_eq!(
        found,
        Some(container(second, Some("{}"))),
        "a folder is no file"
    );
}

#[tokio::test(start_paused = true)]
async fn an_empty_repo_has_no_files_and_a_gap_is_no_answer() {
    let mut empty = repo();
    empty["defaultBranchRef"] = Value::Null;
    empty["root"] = Value::Null;
    assert_eq!(root(&empty).await, Ok(RepoRoot::default()));

    for gap in [Value::Null, json!({})] {
        let mut repo = repo();
        repo["root"] = gap;
        assert!(root(&repo).await.is_err());
    }
    let error = ("FORBIDDEN", "repository.root");
    let reply = Reply::graph(&json!({"repository": repo()}), &[error]);
    assert!(answered(reply).await.is_err());
}
