//! Whom GitHub asks for a review by itself once a pull request is no draft any more.

use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use super::changes;
use super::error::Failed;
use super::line::WHOLE_READ_OF_USER;
use super::prs::{Account, person};
use super::reader::Reader;
use super::workflows::{owner_and_name, whole_but_files};
use crate::domain::code_owners::{CodeOwners, MOST_BYTES, PLACES};
use crate::domain::{ChangeSize, Changes, FileChange, HowBig, Most, Owners, PrId, ToTeam};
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

/// Where the answer has each of the files.
const AT_FILES: [&str; 3] = [
    "repository.pullRequest.baseRef.target.github",
    "repository.pullRequest.baseRef.target.root",
    "repository.pullRequest.baseRef.target.docs",
];

/// What Git calls a link to another file.
const LINK: u32 = 0o120_000;

const CUT: &str = "Not all changed files could be read.";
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

/// What GitHub knows of what the user reads before the team gets the pull request. Each of
/// the two is worth showing without the other.
pub(super) async fn for_team(on: &Reader, pr: &PrId) -> Result<ToTeam, Failed> {
    let (owners, size) = match read(on, pr).await {
        (Err(why), Err(_)) => return Err(why),
        both => both,
    };
    let most = Most::Unread;
    Ok(ToTeam {
        owners: owners.unwrap_or_else(|why| Owners {
            names: Vec::new(),
            unread: Some(why.to_string()),
        }),
        size: size.map_or(HowBig::Unread, |size| HowBig::Known { size, most }),
        work: None,
    })
}

/// One after the other, since only one request of the user is out at a time. The files get
/// the time that the owners leave, so whoever waits still gets the one that was there.
async fn read(on: &Reader, pr: &PrId) -> (Result<Owners, Failed>, Result<ChangeSize, Failed>) {
    let end = Instant::now() + WHOLE_READ_OF_USER;
    let file = file_of_owners(on, pr).await;
    let changes = changes::read_until(on, pr, end).await;
    let size = changes.as_ref().map(ChangeSize::of).map_err(Clone::clone);
    let owners = match file {
        Ok(Some(file)) => file.owners(changes).await,
        Ok(None) => Ok(Owners::default()),
        Err(why) => Err(why),
    };
    (owners, size)
}

/// The one that counts, if there is one.
struct OwnersFile {
    place: &'static str,
    /// `None` if GitHub doesn't show it.
    text: Option<String>,
    /// Nobody asks the author.
    author: Option<String>,
}

impl OwnersFile {
    async fn owners(self, changes: Result<Changes, Failed>) -> Result<Owners, Failed> {
        let Some(text) = self.text else {
            return Ok(Owners {
                names: Vec::new(),
                unread: Some(format!("GitHub doesn't show the text of {}.", self.place)),
            });
        };
        // GitHub does as if it weren't there.
        if text.len() >= MOST_BYTES {
            return Ok(Owners::default());
        }
        let changes = changes?;
        let stopping = || Failed::NoAnswer("cruisectl is stopping.".into());
        // Many short lines are much work too.
        let size = text.len().saturating_mul(changes.files.len());
        let work = move || owners(&text, &changes, self.author.as_deref());
        aside(size, work).await.ok_or_else(stopping)
    }
}

async fn file_of_owners(on: &Reader, pr: &PrId) -> Result<Option<OwnersFile>, Failed> {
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
    let answer: Answer = whole_but_files(on.ask(OWNERS, variables).await?, &AT_FILES)?;
    let pull = answer.repository.pull_request.ok_or(Failed::NotFound)?;
    let files = pull.base_ref.and_then(|base| base.target);
    let gone = || Failed::Refused("The branch that it goes into is gone.".into());
    let files = files.ok_or_else(gone)?;
    let files = [files.github, files.root, files.docs];
    let mut files = PLACES.into_iter().zip(files);
    let first = files.find_map(|(place, file)| Some((place, file?)));
    let author = pull.author.as_ref();
    let author = author.map(|author| person(Some(author)).name);
    Ok(first.map(|(place, file)| OwnersFile {
        place,
        text: file.text(),
        author,
    }))
}

fn owners(text: &str, changes: &Changes, author: Option<&str>) -> Owners {
    let file = CodeOwners::read(text);
    let paths = changes.files.iter().flat_map(|file| {
        let old = file.old_path.as_deref();
        std::iter::once(&*file.path).chain(old)
    });
    let names = file.of_all(paths, author);
    let is_odd = |file: &FileChange| file.has_odd_path || file.has_odd_old_path;
    let reasons = [
        (names.is_none(), TOO_MUCH),
        (changes.is_cut, CUT),
        (changes.files.iter().any(is_odd), ODD_NAME),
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
