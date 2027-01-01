use serde_json::{Value, json};

use super::{ROOT, read};
use crate::domain::repo_check::{RepoGuides, UnreadGuide};
use crate::domain::{DevContainer, RepoHead, RepoRoot, Sha};
use crate::github::error::Failed;
use crate::github::fake::{Data, GitHubReply, Reply};
use crate::github::reader::Reader;
use crate::github::tests::start;

fn repo() -> Value {
    json!({
        "defaultBranchRef": {"name": "trunk", "target": {"oid": "a1b2c3"}},
        "root": {"entries": [
            {"name": "src", "type": "tree"},
            {"name": "package-lock.json", "type": "blob"},
            {"name": "uv.lock", "type": "tree"},
            {"name": "vendor", "type": "commit"},
        ]},
        "inFolder": null,
        "inRoot": null,
        "agents": null,
        "claude": null,
        "gemini": null,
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

#[tokio::test(start_paused = true)]
async fn the_newest_commit_comes_with_the_name_of_its_branch() {
    let root = root(&repo()).await.expect("an answer");
    let head = RepoHead {
        branch: "trunk".into(),
        commit: Sha("a1b2c3".into()),
    };
    assert_eq!(root.head, Some(head));
}

#[tokio::test(start_paused = true)]
async fn a_guide_that_cannot_be_read_is_not_missing() {
    let mut repo = repo();
    assert_eq!(
        root(&repo).await.expect("an answer").guides,
        RepoGuides::default()
    );
    repo["agents"] = json!({"text": "Run make.", "isTruncated": false});
    repo["claude"] = json!({"text": "AGENTS.md", "isTruncated": false});
    let guides = root(&repo).await.expect("an answer").guides;
    assert_eq!(guides.texts, ["Run make.", "AGENTS.md"]);
    assert_eq!((guides.for_gemini, guides.left_out), (None, Vec::new()));
    repo["gemini"] = json!({"text": "Run it.", "isTruncated": false});
    let guides = root(&repo).await.expect("an answer").guides;
    assert_eq!(guides.for_gemini.as_deref(), Some("Run it."));
    assert_eq!(guides.texts.len(), 2);

    // A part of it could leave out what matters.
    repo["agents"] = json!({"text": "Run", "isTruncated": true});
    repo["claude"] = json!({"text": null, "isTruncated": false});
    repo["gemini"] = json!({"text": "Run", "isTruncated": true});
    let guides = root(&repo).await.expect("an answer").guides;
    let unread = |name: &str, why: &str| UnreadGuide {
        name: name.into(),
        why: why.into(),
    };
    assert_eq!((guides.texts, guides.for_gemini), (Vec::new(), None));
    let expected = [
        unread("AGENTS.md", "it is too large"),
        unread("CLAUDE.md", "it isn't a text"),
        unread("GEMINI.md", "it is too large"),
    ];
    assert_eq!(guides.left_out, expected);

    // A folder with this name.
    repo["agents"] = json!({});
    repo["claude"] = json!({});
    repo["gemini"] = json!({});
    let guides = root(&repo).await.expect("an answer").guides;
    assert_eq!(guides, RepoGuides::default());
}
