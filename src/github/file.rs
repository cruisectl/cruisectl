//! A whole file of a pull request.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use tokio::time::Instant;

use super::error::{Failed, unreadable};
use super::line::WHOLE_READ_OF_USER;
use super::reader::Reader;
use super::workflows::owner_and_name;
use crate::domain::{PrId, Sha};
use crate::http::aside::aside;

/// In bytes. An answer that is longer in Base64 doesn't fit.
const LARGEST: u64 = 20 * 1024 * 1024;

const NO_FILE: &str = "This is a link or a folder, so there is no file to open.";
const TOO_LARGE: &str = "This file is too large to open it from here.";

/// GitHub answers with a list for a folder.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Found {
    File(Described),
    Other(serde::de::IgnoredAny),
}

#[derive(Clone, Deserialize)]
struct Described {
    #[serde(rename = "type")]
    kind: String,
    size: u64,
    sha: String,
    content: Option<String>,
    encoding: Option<String>,
}

#[derive(Clone, Deserialize)]
struct Blob {
    content: String,
    encoding: String,
}

/// As it is in this commit, whatever came after it.
pub(super) async fn read(
    on: &Reader,
    pr: &PrId,
    commit: &Sha,
    path: &str,
) -> Result<Vec<u8>, Failed> {
    let (owner, name) = owner_and_name(&pr.repo)?;
    if !commit.is_id() {
        return Err(Failed::Refused("This is no commit.".into()));
    }
    let on = on.until(Instant::now() + WHOLE_READ_OF_USER);
    let start = ["repos", owner, name, "contents"];
    let at: Vec<&str> = start.into_iter().chain(path.split('/')).collect();
    let found = on.get::<Found>(&at, &[("ref", &commit.0)]).await?;
    let (Found::File(file), _) = Arc::unwrap_or_clone(found.into_inner()).split() else {
        return Err(Failed::Refused(NO_FILE.into()));
    };
    if file.kind != "file" {
        return Err(Failed::Refused(NO_FILE.into()));
    }
    if file.size > LARGEST {
        return Err(Failed::Refused(TOO_LARGE.into()));
    }
    let bytes = match (file.content, file.encoding.as_deref()) {
        (Some(content), Some("base64")) => decoded(content).await?,
        // GitHub sends larger files only in this way.
        _ => {
            let at = ["repos", owner, name, "git", "blobs", &file.sha];
            let blob = on.get::<Blob>(&at, &[]).await?;
            let (blob, _) = Arc::unwrap_or_clone(blob.into_inner()).split();
            if blob.encoding != "base64" {
                return Err(unreadable());
            }
            decoded(blob.content).await?
        }
    };
    // Half a file would look like all of it.
    if bytes.len() as u64 != file.size {
        return Err(unreadable());
    }
    Ok(bytes)
}

/// GitHub breaks the text into lines.
async fn decoded(mut content: String) -> Result<Vec<u8>, Failed> {
    let size = content.len();
    let work = move || {
        content.retain(|c| !c.is_ascii_whitespace());
        STANDARD.decode(content)
    };
    let stopping = || Failed::NoAnswer("cruisectl is stopping.".into());
    let bytes = aside(size, work).await.ok_or_else(stopping)?;
    bytes.map_err(|_| unreadable())
}
