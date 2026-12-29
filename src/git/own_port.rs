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
use super::work_folder::{WorkFolder, WorkFolders, hash, name_of};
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

/// What a shell of the user gets.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ForShell {
    pub variables: Vec<(String, String)>,
    /// Why some are missing although the shell may be in a work folder.
    pub lacks: Option<GitError>,
}

impl ForShell {
    /// The names of those that are missing for [`ForShell::lacks`].
    pub fn missing(&self) -> Vec<&'static str> {
        let has = |name: &str| self.variables.iter().any(|(known, _)| known == name);
        let all = [STORY, PORT].into_iter();
        all.filter(|name| self.lacks.is_some() && !has(name))
            .collect()
    }
}

/// A work folder by what makes it different from all others.
struct Own {
    /// Its real path.
    path: PathBuf,
    /// Such as `shop/pay/feat~PAY-142-round-totals`.
    name: String,
    /// The name of the profile: the same story can be in two of them.
    profile: String,
}

impl WorkFolders {
    /// The variables with the name and the port of this story. No port in `taken` is used, such as
    /// one of this computer that the sandbox leads to.
    ///
    /// The port stays the same as long as the work folder is there and nobody else has it. Nothing
    /// looks at what other programs of this computer use.
    pub async fn own_variables(
        &self,
        folder: &WorkFolder,
        taken: Vec<u16>,
    ) -> Result<Vec<(String, String)>, GitError> {
        self.check(folder).await?;
        let root = self.store.data.join("work");
        let repo = self.store.repo().name.as_str().to_owned();
        let name = format!("{repo}/{}", name_of(&folder.branch));
        let (place, path) = (root.clone(), folder.path.clone());
        let apart = self.apart.clone();
        let own = on_disk(move || {
            if let Some(apart) = apart {
                return Ok(Own {
                    path: real(&path)?.ok_or(GitError::Missing(path))?,
                    // No story has this name, since each one has a branch between two `/`.
                    name: format!("{repo}//{}", apart.name),
                    profile: profile_of(&apart.from.join("work")),
                });
            }
            // With links among the folders, a shell finds it under the name of the real one.
            if let Some(own) = Own::around(&place, &path)? {
                return Ok(own);
            }
            Ok(Own {
                path: real(&path)?.ok_or(GitError::Missing(path))?,
                name,
                profile: profile_of(&place),
            })
        });
        let own = own.await?;
        let story = (STORY.into(), own.story());
        let port = own.port(root, taken).await?;
        Ok(vec![story, (PORT.into(), port.to_string())])
    }
}

/// The same for a shell in any folder. It has none if that isn't in a work folder. All of those
/// are below `root`, which is `work` in the data folder of the profile.
///
/// If a link leads from there to another disk, a shell on that disk has none either: by its path,
/// nobody can tell where it is.
pub async fn variables_for_shell(root: &Path, folder: &Path) -> ForShell {
    let (place, path) = (root.to_path_buf(), folder.to_path_buf());
    let own = match on_disk(move || Own::around(&place, &path)).await {
        Ok(Some(own)) => own,
        Ok(None) => return ForShell::default(),
        Err(error) => {
            return ForShell {
                lacks: Some(error),
                ..ForShell::default()
            };
        }
    };
    let mut variables = vec![(STORY.into(), own.story())];
    let lacks = match own.port(root.to_path_buf(), Vec::new()).await {
        Ok(port) => {
            variables.push((PORT.into(), port.to_string()));
            None
        }
        Err(error) => Some(error),
    };
    ForShell { variables, lacks }
}

impl Own {
    /// The work folder that this one is in, if it surely is in one or in none.
    fn around(root: &Path, folder: &Path) -> Result<Option<Self>, GitError> {
        let (Some(real_root), Some(folder)) = (real(root)?, real(folder)?) else {
            return Ok(None);
        };
        let Ok(below) = folder.strip_prefix(&real_root) else {
            return Ok(None);
        };
        let parts: Option<Vec<&str>> = below.iter().take(3).map(|part| part.to_str()).collect();
        let Some(parts) = parts.filter(|parts| parts.len() == 3) else {
            return Ok(None);
        };
        let name = parts.join("/");
        let path = real_root.join(&name);
        let data = path.join(".git");
        let has_data = match fs::metadata(&data) {
            Ok(data) => data.is_dir(),
            Err(error) if is_missing(&error) => false,
            Err(error) => return Err(GitError::file(&data, &error)),
        };
        Ok(has_data.then(|| Self {
            path,
            name,
            profile: profile_of(root),
        }))
    }

    fn hash(&self) -> u64 {
        hash(&format!("{}/{}", self.profile, self.name))
    }

    async fn port(self, root: PathBuf, taken: Vec<u16>) -> Result<u16, GitError> {
        // Not beside the target if the root is a link: that folder isn't ours.
        let locks = root.with_file_name("git");
        let lock = on_disk(move || Ok(private_folder(&locks)?.join("ports"))).await?;
        let lock = Lock::wait(lock, PATIENCE)
            .await
            .map_err(|error| match error {
                GitError::AlreadyWorking => GitError::PortsBusy,
                error => error,
            })?;
        on_disk(move || {
            let _lock = lock;
            port_of(&root, &self, &taken)
        })
        .await
    }

    /// Good as the name of a database, and nothing in it means anything to a shell. The end almost
    /// surely makes it another one for each branch, repo and profile, however similar their names are.
    fn story(&self) -> String {
        let branch = self.name.rsplit('/').next().unwrap_or_default();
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
        let hash = self.hash();
        let end = format!("{:08x}", (hash ^ (hash >> 32)) & 0xffff_ffff);
        text.truncate(LONGEST_NAME - end.len() - 1);
        format!("{}_{end}", text.trim_end_matches('_'))
    }
}

/// The name of the data folder, whose own path has to be without links already. If `work` in it is
/// a link, that isn't followed. A data folder that is moved to one with another name gives new
/// names.
fn profile_of(root: &Path) -> String {
    let name = root.parent().and_then(Path::file_name);
    name.unwrap_or_default().to_string_lossy().into_owned()
}

/// The path without links. `None` if nothing is there.
fn real(path: &Path) -> Result<Option<PathBuf>, GitError> {
    match path.canonicalize() {
        Ok(real) => Ok(Some(real)),
        Err(error) if is_missing(&error) => Ok(None),
        Err(error) => Err(GitError::file(path, &error)),
    }
}

/// Before a folder comes back from the trash: somebody else can work with its port by now.
pub(super) fn forget_port(folder: &Path) -> Result<(), GitError> {
    let file = file_in(folder);
    match fs::remove_file(&file) {
        Err(error) if !is_missing(&error) => Err(GitError::file(&file, &error)),
        _ => Ok(()),
    }
}

/// Only with the lock.
fn port_of(root: &Path, own: &Own, taken: &[u16]) -> Result<u16, GitError> {
    let mut others = BTreeSet::new();
    for owner in inside(root)? {
        for repo in inside(&owner)? {
            for folder in inside(&repo)? {
                // With a link, it can be there under two names.
                if real(&folder)?.is_some_and(|real| real != own.path) {
                    others.extend(saved(&folder)?);
                }
            }
        }
    }
    let is_free = |port: &u16| !others.contains(port) && !taken.contains(port);
    // A folder that somebody moved back by hand can have the port that another one got meanwhile.
    if let Some(port) = saved(&own.path)?.filter(is_free) {
        return Ok(port);
    }
    let start = u16::try_from(own.hash() % u64::from(COUNT)).unwrap_or_default();
    let mut all = (0..COUNT).map(|step| FIRST + (start + step) % COUNT);
    let port = all.find(is_free);
    let port = port.ok_or_else(|| GitError::Failed("no port is left for this story".into()))?;
    let file = file_in(&own.path);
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
