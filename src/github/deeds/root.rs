//! What the root of a repository has on its default branch.

use serde::Deserialize;
use serde_json::json;

use super::now::{Answer, whole};
use crate::domain::repo_check::{RepoGuides, UnreadGuide};
use crate::domain::{DevContainer, RepoHead, RepoRoot, Sha};
use crate::github::error::{Failed, unreadable};
use crate::github::reader::Reader;
use crate::github::workflows::owner_and_name;

/// `HEAD` is the default branch, whatever its name is.
const ROOT: &str = "query RepoRoot($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    defaultBranchRef { name target { oid } }
    root: object(expression: \"HEAD:\") { ... on Tree { entries { name type } } }
    inFolder: object(expression: \"HEAD:.devcontainer/devcontainer.json\") { ...text }
    inRoot: object(expression: \"HEAD:.devcontainer.json\") { ...text }
    agents: object(expression: \"HEAD:AGENTS.md\") { ...text }
    claude: object(expression: \"HEAD:CLAUDE.md\") { ...text }
    gemini: object(expression: \"HEAD:GEMINI.md\") { ...text }
  }
}
fragment text on Blob { text isTruncated }";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    default_branch_ref: Option<Head>,
    root: Option<Tree>,
    in_folder: Option<Blob>,
    in_root: Option<Blob>,
    agents: Option<Blob>,
    claude: Option<Blob>,
    gemini: Option<Blob>,
}

#[derive(Deserialize)]
struct Head {
    name: String,
    target: Newest,
}

#[derive(Deserialize)]
struct Newest {
    oid: String,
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
    let Some(head) = read.default_branch_ref else {
        // Nobody has pushed anything yet.
        return Ok(RepoRoot::default());
    };
    let entries = read.root.and_then(|root| root.entries);
    let files = entries.ok_or_else(unreadable)?.into_iter();
    let files = files.filter(|entry| entry.kind == "blob");
    let in_folder = of(".devcontainer/devcontainer.json", read.in_folder);
    let mut guides = RepoGuides::default();
    for (name, blob) in [("AGENTS.md", read.agents), ("CLAUDE.md", read.claude)] {
        let text = text_of(&mut guides.left_out, name, blob);
        guides.texts.extend(text);
    }
    guides.for_gemini = text_of(&mut guides.left_out, "GEMINI.md", read.gemini);
    Ok(RepoRoot {
        files: files.map(|entry| entry.name).collect(),
        devcontainer: in_folder.or_else(|| of(".devcontainer.json", read.in_root)),
        guides,
        head: Some(RepoHead {
            branch: head.name,
            commit: Sha(head.target.oid),
        }),
    })
}

/// For a link, the text is the path that it leads to, as in Git.
fn text_of(left_out: &mut Vec<UnreadGuide>, name: &str, blob: Option<Blob>) -> Option<String> {
    let blob = blob?;
    let why = match (blob.is_truncated, blob.text) {
        // It is a folder.
        (None, _) => return None,
        (Some(false), Some(text)) => return Some(text),
        (Some(true), _) => "it is too large",
        (Some(false), None) => "it isn't a text",
    };
    left_out.push(UnreadGuide {
        name: name.into(),
        why: why.into(),
    });
    None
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
