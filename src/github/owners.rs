//! Whom GitHub asks for a review by itself once a pull request is no draft any more.

use serde::Deserialize;
use serde_json::json;

use super::changes;
use super::error::Failed;
use super::prs::{Account, person};
use super::reader::Reader;
use super::workflows::{owner_and_name, whole};
use crate::domain::code_owners::{CodeOwners, MOST_BYTES, PLACES};
use crate::domain::{ChangeSize, Changes, HowBig, Owners, PrId, ToTeam};
use crate::http::aside::aside;

/// GitHub takes the file from the branch that the pull request goes into.
const OWNERS: &str = "query CodeOwners(
  $owner: String!, $name: String!, $number: Int!
  $github: String!, $root: String!, $docs: String!
) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      author { __typename login }
      baseRef { target { ...on Commit {
        github: file(path: $github) { ...Text }
        root: file(path: $root) { ...Text }
        docs: file(path: $docs) { ...Text }
      } } }
    }
  }
}
fragment Text on TreeEntry { mode object { ...on Blob { text isTruncated } } }";

/// What Git calls a link to another file.
const LINK: u32 = 0o120_000;

const CUT: &str = "GitHub doesn't list all changed files.";
const UNCLEAR: &str = "CODEOWNERS has a line that GitHub doesn't support.";
const ODD_NAME: &str = "A changed file has a name that can't be shown.";
const TOO_MUCH: &str = "There are too many files and owners to compare them.";

#[derive(Deserialize)]
struct Answer {
    repository: Repo,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    pull_request: Option<Pull>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pull {
    author: Option<Account>,
    base_ref: Option<Base>,
}

#[derive(Deserialize)]
struct Base {
    target: Option<Files>,
}

#[derive(Deserialize)]
struct Files {
    github: Option<File>,
    root: Option<File>,
    docs: Option<File>,
}

#[derive(Deserialize)]
struct File {
    mode: u32,
    object: Option<Blob>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Blob {
    text: Option<String>,
    is_truncated: bool,
}

impl File {
    fn text(self) -> Option<String> {
        let blob = self.object.filter(|_| self.mode != LINK)?;
        blob.text.filter(|_| !blob.is_truncated)
    }
}

/// What GitHub knows of what the user reads before the team gets the pull request.
pub(super) async fn for_team(on: &Reader, pr: &PrId) -> Result<ToTeam, Failed> {
    let owners = read(on, pr).await?;
    // The names are worth showing without the size too.
    let size = changes::read(on, pr)
        .await
        .map_or(HowBig::Unread, |changes| {
            let size = ChangeSize::of(&changes);
            HowBig::Known { size, most: None }
        });
    Ok(ToTeam {
        owners,
        size,
        work: None,
    })
}

async fn read(on: &Reader, pr: &PrId) -> Result<Owners, Failed> {
    let (owner, name) = owner_and_name(&pr.repo)?;
    let [github, root, docs] = PLACES;
    let variables = json!({
        "owner": owner,
        "name": name,
        "number": pr.number,
        "github": github,
        "root": root,
        "docs": docs,
    });
    let answer: Answer = whole(on.ask(OWNERS, variables).await?)?;
    let pull = answer.repository.pull_request.ok_or(Failed::NotFound)?;
    let files = pull.base_ref.and_then(|base| base.target);
    let gone = || Failed::Refused("The branch that it goes into is gone.".into());
    let files = files.ok_or_else(gone)?;
    let files = [files.github, files.root, files.docs];
    let mut files = PLACES.into_iter().zip(files);
    let first = files.find_map(|(place, file)| Some((place, file?)));
    let Some((place, file)) = first else {
        return Ok(Owners::default());
    };
    let Some(text) = file.text() else {
        return Ok(Owners {
            names: Vec::new(),
            unread: Some(format!("GitHub doesn't show the text of {place}.")),
        });
    };
    // GitHub does as if it weren't there.
    if text.len() >= MOST_BYTES {
        return Ok(Owners::default());
    }
    let author = pull.author.as_ref();
    let author = author.map(|author| person(Some(author)).name);
    let changes = changes::read(on, pr).await?;
    let stopping = || Failed::NoAnswer("cruisectl is stopping.".into());
    // Many short lines are much work too.
    let size = text.len().saturating_mul(changes.files.len());
    let work = move || owners(&text, &changes, author.as_deref());
    aside(size, work).await.ok_or_else(stopping)
}

fn owners(text: &str, changes: &Changes, author: Option<&str>) -> Owners {
    let file = CodeOwners::read(text);
    let paths = changes.files.iter().flat_map(|file| {
        let old = file.old_path.as_deref();
        std::iter::once(&*file.path).chain(old)
    });
    let names = file.of_all(paths, author);
    let reasons = [
        (names.is_none(), TOO_MUCH),
        (changes.is_cut, CUT),
        (changes.files.iter().any(|file| file.has_odd_path), ODD_NAME),
        (file.is_unclear(), UNCLEAR),
    ];
    let reasons = reasons.into_iter().filter(|(is_so, _)| *is_so);
    let reasons: Vec<&str> = reasons.map(|(_, why)| why).collect();
    Owners {
        names: names.unwrap_or_default(),
        unread: (!reasons.is_empty()).then(|| reasons.join(" ")),
    }
}

#[cfg(test)]
mod tests;
