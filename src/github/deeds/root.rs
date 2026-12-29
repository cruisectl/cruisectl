//! What the root of a repository has on its default branch.

use serde::Deserialize;
use serde_json::json;

use super::now::{Answer, whole};
use crate::domain::{DevContainer, RepoRoot};
use crate::github::error::{Failed, unreadable};
use crate::github::reader::Reader;
use crate::github::workflows::owner_and_name;

/// `HEAD` is the default branch, whatever its name is.
const ROOT: &str = "query RepoRoot($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    defaultBranchRef { name }
    root: object(expression: \"HEAD:\") { ... on Tree { entries { name type } } }
    inFolder: object(expression: \"HEAD:.devcontainer/devcontainer.json\") { ...text }
    inRoot: object(expression: \"HEAD:.devcontainer.json\") { ...text }
  }
}
fragment text on Blob { text isTruncated }";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    default_branch_ref: Option<Named>,
    root: Option<Tree>,
    in_folder: Option<Blob>,
    in_root: Option<Blob>,
}

#[derive(Deserialize)]
struct Named {
    #[serde(rename = "name")]
    _name: String,
}

#[derive(Deserialize)]
struct Tree {
    entries: Option<Vec<Entry>>,
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    #[serde(rename = "type")]
    kind: String,
}

/// Without its fields, it is a folder.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Blob {
    text: Option<String>,
    is_truncated: Option<bool>,
}

pub(in crate::github) async fn read(on: &Reader, repo: &str) -> Result<RepoRoot, Failed> {
    let (owner, name) = owner_and_name(repo)?;
    let variables = json!({"owner": owner, "name": name});
    let read = on.ask::<Answer<Repo>>(ROOT, variables).await?;
    let read = whole(read, |_| false)?.repository;
    if read.default_branch_ref.is_none() {
        // Nobody has pushed anything yet.
        return Ok(RepoRoot::default());
    }
    let entries = read.root.and_then(|root| root.entries);
    let files = entries.ok_or_else(unreadable)?.into_iter();
    let files = files.filter(|entry| entry.kind == "blob");
    let in_folder = of(".devcontainer/devcontainer.json", read.in_folder);
    Ok(RepoRoot {
        files: files.map(|entry| entry.name).collect(),
        devcontainer: in_folder.or_else(|| of(".devcontainer.json", read.in_root)),
    })
}

fn of(path: &str, blob: Option<Blob>) -> Option<DevContainer> {
    let blob = blob?;
    let is_whole = !blob.is_truncated?;
    Some(DevContainer {
        path: path.into(),
        text: blob.text.filter(|_| is_whole),
    })
}

#[cfg(test)]
mod tests;
