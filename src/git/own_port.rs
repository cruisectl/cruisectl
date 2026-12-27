//! A name and a port for each work folder, so that what runs for one story doesn't get in the way
//! of another one.
//!
//! In a sandbox, two servers can use the same port anyway. But a shell of the user has no
//! sandbox, and `local_port` leads all stories to the same database.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::error::GitError;
use super::files::{is_missing, on_disk, private_folder, read_small};
use super::lock::Lock;
use super::work_folder::{WorkFolder, WorkFolders, hash};
use crate::files::replace;

const STORY: &str = "CRUISECTL_STORY";
const PORT: &str = "CRUISECTL_PORT";
/// Linux gives the ports from 32768 on to any program that asks for none by its number.
const FIRST: u16 = 20_000;
const COUNT: u16 = 10_000;
/// In the Git folder of the work folder, so it goes with it.
const FILE: &str = "cruisectl-port";
const PATIENCE: Duration = Duration::from_secs(5);
/// Many databases take names up to 63 bytes, and some projects add an ending of their own.
const LONGEST_NAME: usize = 40;

impl WorkFolders {
    /// The variables with the name and the port of this story. No port in `taken` is used, such as
    /// one of this computer that the sandbox leads to.
    pub async fn own_variables(
        &self,
        folder: &WorkFolder,
        taken: Vec<u16>,
    ) -> Result<Vec<(String, String)>, GitError> {
        self.check(folder).await?;
        own_variables(&self.store.data.join("work"), &folder.path, taken).await
    }
}

/// The same for any folder. There are none if it isn't in a work folder. All of those are below
/// `root`, which is `work` in the data folder of the profile.
///
/// The port stays the same as long as the work folder is there and nobody else has it. Nothing
/// looks at what other programs of this computer use.
pub async fn own_variables(
    root: &Path,
    folder: &Path,
    taken: Vec<u16>,
) -> Result<Vec<(String, String)>, GitError> {
    let (root, folder) = (root.to_path_buf(), folder.to_path_buf());
    let found = on_disk(move || {
        let Some((root, name)) = work_folder_of(&root, &folder) else {
            return Ok(None);
        };
        let locks = root.with_file_name("git");
        Ok(Some((private_folder(&locks)?.join("ports"), root, name)))
    });
    let Some((lock, root, name)) = found.await? else {
        return Ok(Vec::new());
    };
    let lock = Lock::wait(lock, PATIENCE).await?;
    on_disk(move || {
        let _lock = lock;
        let port = port_of(&root, &name, &taken)?;
        Ok(vec![
            (STORY.into(), story(&name)),
            (PORT.into(), port.to_string()),
        ])
    })
    .await
}

/// The real path of the root, and the name of the work folder below it, such as
/// `shop/pay/feat~PAY-142-round-totals`.
fn work_folder_of(root: &Path, folder: &Path) -> Option<(PathBuf, String)> {
    let (root, folder) = (root.canonicalize().ok()?, folder.canonicalize().ok()?);
    let parts = folder.strip_prefix(&root).ok()?.iter().take(3);
    let parts: Vec<&str> = parts.map(|part| part.to_str()).collect::<Option<_>>()?;
    let name = parts.join("/");
    let is_one = parts.len() == 3 && root.join(&name).join(".git").is_dir();
    is_one.then_some((root, name))
}

/// Only with the lock.
fn port_of(root: &Path, name: &str, taken: &[u16]) -> Result<u16, GitError> {
    let own = root.join(name);
    let mut others = BTreeSet::new();
    for owner in inside(root)? {
        for repo in inside(&owner)? {
            for folder in inside(&repo)?.into_iter().filter(|folder| *folder != own) {
                others.extend(saved(&folder)?);
            }
        }
    }
    let is_free = |port: &u16| !others.contains(port) && !taken.contains(port);
    // A folder that was put back can have the port that another one got meanwhile.
    if let Some(port) = saved(&own)?.filter(is_free) {
        return Ok(port);
    }
    let start = u16::try_from(hash(name) % u64::from(COUNT)).unwrap_or_default();
    let mut all = (0..COUNT).map(|step| FIRST + (start + step) % COUNT);
    let port = all.find(is_free);
    let port = port.ok_or_else(|| GitError::Failed("no port is left for this story".into()))?;
    let file = file_in(&own);
    replace(&file, format!("{port}\n")).map_err(|error| GitError::file(&file, &error))?;
    Ok(port)
}

fn file_in(folder: &Path) -> PathBuf {
    folder.join(".git").join(FILE)
}

/// The port that a work folder has. A damaged file is as none: that folder gets another one too.
fn saved(folder: &Path) -> Result<Option<u16>, GitError> {
    let text = read_small(&file_in(folder))?;
    let port = text.and_then(|text| String::from_utf8(text).ok()?.trim().parse().ok());
    Ok(port.filter(|port| (FIRST..FIRST + COUNT).contains(port)))
}

fn inside(folder: &Path) -> Result<Vec<PathBuf>, GitError> {
    let failed = |error| GitError::file(folder, &error);
    match fs::read_dir(folder) {
        Err(error) if is_missing(&error) => Ok(Vec::new()),
        all => all
            .map_err(failed)?
            .map(|entry| Ok(entry.map_err(failed)?.path()))
            .collect(),
    }
}

/// Good as the name of a database, and nothing in it means anything to a shell. The end makes it
/// another one for each branch and repo, however similar their names are.
fn story(name: &str) -> String {
    let branch = name.rsplit('/').next().unwrap_or_default();
    let mut text = String::new();
    for c in branch.chars() {
        if c.is_ascii_alphanumeric() {
            text.push(c.to_ascii_lowercase());
        } else if !text.is_empty() && !text.ends_with('_') {
            text.push('_');
        }
    }
    // Some databases want a letter first.
    if !text.starts_with(|c: char| c.is_ascii_lowercase()) {
        text.insert_str(0, "s_");
    }
    let hash = hash(name);
    let end = format!("{:08x}", (hash ^ (hash >> 32)) & 0xffff_ffff);
    text.truncate(LONGEST_NAME - end.len() - 1);
    format!("{}_{end}", text.trim_end_matches('_'))
}
