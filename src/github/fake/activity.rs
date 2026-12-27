//! What people did in the repos of the small GitHub, for the questions of a report.

use std::collections::BTreeMap;

use jiff::Timestamp;
use serde_json::{Value, json};

use super::{Data, Reply};

/// GitHub gives at most so many at once.
const MOST: usize = 100;

/// A repo with what was done in it. All lists have the newest first.
#[derive(Clone, Default)]
pub(crate) struct Repo {
    /// Those that the user has to do with.
    pub(crate) mine: Vec<Value>,
    pub(crate) merged: Vec<Value>,
    /// Commits of the user on the default branch.
    pub(crate) commits: Vec<Value>,
    pub(crate) deployments: Vec<Value>,
    /// The name of today, if it had another one before.
    pub(crate) renamed: Option<String>,
    /// Parts that GitHub refuses, as pairs of the name of the question and a path.
    pub(crate) refused: Vec<(&'static str, &'static str)>,
}

/// These repos, and all others don't exist.
pub(crate) fn with_repos(data: Data, repos: &[(&str, Repo)]) -> Data {
    let repos: BTreeMap<String, Repo> = repos
        .iter()
        .map(|(name, repo)| (name.to_string(), repo.clone()))
        .collect();
    let same = repos.clone();
    data.answers("DoneInPrs", move |asked| in_prs(&repos, asked))
        .answers("DoneInRepo", move |asked| in_repo(&same, asked))
}

fn in_prs(repos: &BTreeMap<String, Repo>, asked: &Value) -> Reply {
    let Some((name, repo)) = find(repos, asked) else {
        return nothing();
    };
    let search = asked["search"].as_str().expect("a search");
    // Only today's name finds something.
    let is_found = search.contains(&format!("repo:{name} "));
    let since = search.split("updated:>=").nth(1).expect("a time");
    let since: Timestamp = since
        .split(' ')
        .next()
        .and_then(|since| since.parse().ok())
        .expect("a time");
    assert!(search.contains("is:pr "), "{search}");
    assert!(search.contains("(involves:@me OR reviewed-by:@me)"));
    // GitHub gives `null` for something that it doesn't want to show.
    let is_new = |pr: &&Value| is_found && (pr.is_null() || time(&pr["updatedAt"]) >= since);
    let prs: Vec<Value> = repo.mine.iter().filter(is_new).cloned().collect();
    let data = json!({
        "viewer": {"id": "U_alex"},
        "repository": {"nameWithOwner": name},
        "prs": page(&prs, asked, "after"),
    });
    reply("DoneInPrs", repo, data)
}

fn in_repo(repos: &BTreeMap<String, Repo>, asked: &Value) -> Reply {
    let Some((_, repo)) = find(repos, asked) else {
        return nothing();
    };
    assert_eq!(asked["me"], "U_alex", "GitHub knows no other ID here");
    let since = time(&asked["since"]);
    let is_new = |commit: &&Value| time(&commit["authoredDate"]) >= since;
    let commits: Vec<Value> = repo.commits.iter().filter(is_new).cloned().collect();
    let mut answer = json!({});
    if asked["with_commits"] == true {
        let commits = page(&commits, asked, "commits");
        answer["defaultBranchRef"] = json!({"target": {"commits": commits}});
    }
    if asked["with_merged"] == true {
        answer["merged"] = page(&repo.merged, asked, "merged");
    }
    if asked["with_deployments"] == true {
        answer["deployments"] = page(&repo.deployments, asked, "deployments");
    }
    reply("DoneInRepo", repo, json!({"repository": answer}))
}

/// The repo that was asked for, with its name of today.
fn find<'a>(repos: &'a BTreeMap<String, Repo>, asked: &Value) -> Option<(String, &'a Repo)> {
    let text = |name: &str| asked[name].as_str().expect("a text");
    let name = format!("{}/{}", text("owner"), text("name"));
    let is_it =
        |(known, repo): &(&String, &Repo)| **known == name || repo.renamed.as_ref() == Some(&name);
    let (known, repo) = repos.iter().find(is_it)?;
    Some((repo.renamed.clone().unwrap_or_else(|| known.clone()), repo))
}

fn nothing() -> Reply {
    Reply::graph(&json!({"repository": null}), &[("NOT_FOUND", "repository")])
}

fn reply(question: &str, repo: &Repo, mut data: Value) -> Reply {
    let refused = repo.refused.iter().filter(|(of, _)| *of == question);
    let refused: Vec<_> = refused.map(|(_, path)| ("FORBIDDEN", *path)).collect();
    for (_, path) in &refused {
        let path = format!("/{}", path.replace('.', "/"));
        if let Some(part) = data.pointer_mut(&path) {
            *part = Value::Null;
        }
    }
    Reply::graph(&data, &refused)
}

/// The cursors are the places in the list.
fn page(all: &[Value], asked: &Value, cursor: &str) -> Value {
    let first = asked["first"].as_u64().expect("a number");
    let first = usize::try_from(first).expect("a number");
    assert!((1..=MOST).contains(&first), "GitHub gives {MOST} at most");
    let start = asked[cursor]
        .as_str()
        .map_or(0, |at| at.parse().expect("a place"));
    let end = all.len().min(start + first);
    json!({
        "totalCount": all.len(),
        "pageInfo": {"hasNextPage": end < all.len(), "endCursor": end.to_string()},
        "nodes": all[start.min(end)..end],
    })
}

fn time(of: &Value) -> Timestamp {
    of.as_str().and_then(|at| at.parse().ok()).expect("a time")
}
