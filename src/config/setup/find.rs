//! Finds the local repos that have a remote on GitHub.

use std::fs;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use crate::domain::is_github_repo;

const GITHUB: &str = "github.com";
const SKIPPED: [&str; 2] = ["node_modules", "target"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundRepo {
    pub path: PathBuf,
    /// `owner/name` on GitHub. The remote address is not kept, as it may hold a login.
    pub github: String,
}

/// Searches `root` and up to `depth` folders below it, without following links.
pub fn find_repos(root: &Path, depth: usize) -> Vec<FoundRepo> {
    find_repos_while(root, depth, &|| true)
}

/// The same, but ends early once nobody wants it any more.
pub(super) fn find_repos_while(
    root: &Path,
    depth: usize,
    is_wanted: &dyn Fn() -> bool,
) -> Vec<FoundRepo> {
    let mut found = Vec::new();
    let _ = walk(root, depth, GITHUB, &mut |seen| {
        if let Seen::Repo(repo) = seen {
            found.push(repo);
        }
        if is_wanted() {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    });
    found
}

/// What the search comes across.
pub(super) enum Seen {
    Folder,
    Repo(FoundRepo),
    /// A folder or the settings of a repo that can't be read.
    Unread,
}

/// The same for any host, but tells each step, by the names of the folders. `see` can
/// end it.
pub(super) fn walk<B>(
    folder: &Path,
    depth: usize,
    host: &str,
    see: &mut dyn FnMut(Seen) -> ControlFlow<B>,
) -> ControlFlow<B> {
    see(Seen::Folder)?;
    // Only the first working folder of a repo counts, no second one and no submodule.
    let git = folder.join(".git");
    let config = match git.symlink_metadata() {
        Ok(git_is) if git_is.is_dir() => fs::read_to_string(git.join("config")),
        Ok(_) => Ok(String::new()),
        Err(error) => Err(error),
    };
    match config {
        Ok(config) => {
            if let Some(github) = remote_of(&config, host) {
                let path = folder.to_path_buf();
                see(Seen::Repo(FoundRepo { path, github }))?;
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => see(Seen::Unread)?,
    }
    if depth == 0 {
        return ControlFlow::Continue(());
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return see(Seen::Unread);
    };
    let mut names = Vec::new();
    for entry in entries {
        // The type of the entry itself: a link to a folder is not a folder here.
        let entry = entry.and_then(|entry| Ok((entry.file_type()?.is_dir(), entry)));
        let Ok((is_folder, entry)) = entry else {
            see(Seen::Unread)?;
            continue;
        };
        if !is_folder {
            continue;
        }
        match entry.file_name().into_string() {
            Ok(name) if name.starts_with('.') || SKIPPED.contains(&&*name) => {}
            Ok(name) => names.push(name),
            // The settings couldn't name it.
            Err(_) => see(Seen::Unread)?,
        }
    }
    names.sort();
    for name in names {
        walk(&folder.join(name), depth - 1, host, see)?;
    }
    ControlFlow::Continue(())
}

/// `owner/name` of the first remote on this host of GitHub. `None` if the folder has
/// none, or is no repo.
pub fn github_remote(folder: &Path, host: &str) -> Option<String> {
    let git = folder.join(".git");
    if git.is_dir() {
        return remote_in(&git, host);
    }
    let (Data::Own(data) | Data::Shared(data)) = data_elsewhere(folder)?;
    remote_in(&data, host)
}

/// Where the data of a repo is, if not in its folder.
enum Data {
    /// Of a submodule.
    Own(PathBuf),
    /// Of a second working folder.
    Shared(PathBuf),
}

fn data_elsewhere(folder: &Path) -> Option<Data> {
    // A second working folder only names the place of its data, and that names the
    // one that all of them share.
    let place = fs::read_to_string(folder.join(".git")).ok()?;
    let place = folder.join(place.trim().strip_prefix("gitdir:")?.trim());
    Some(match fs::read_to_string(place.join("commondir")) {
        Ok(shared) => Data::Shared(place.join(shared.trim())),
        Err(_) => Data::Own(place),
    })
}

/// The repos that hold this folder, the nearest first, and whether one may be missing.
/// A second working folder leads to the first one, a submodule to the repo around it.
pub(super) fn repos_around(start: &Path) -> (Vec<PathBuf>, bool) {
    let mut repos = Vec::new();
    let (mut has_unread, mut is_lost) = (false, false);
    for folder in start.ancestors() {
        let repo = match folder.join(".git").symlink_metadata() {
            Ok(git) if git.is_dir() => Some(folder.to_path_buf()),
            Ok(_) => match data_elsewhere(folder) {
                Some(Data::Own(data)) if data.is_dir() => None,
                // No repo further out makes up for one that can't be found.
                data => {
                    let first = data.and_then(|data| first_working_folder(&data));
                    has_unread |= first.is_none();
                    first
                }
            },
            Err(error) => {
                has_unread |= error.kind() != io::ErrorKind::NotFound;
                continue;
            }
        };
        is_lost = repo.is_none();
        repos.extend(repo);
    }
    (repos, has_unread || is_lost)
}

/// `None` for a repo that has no first one.
fn first_working_folder(data: &Data) -> Option<PathBuf> {
    let (Data::Own(data) | Data::Shared(data)) = data;
    let data = data.canonicalize().ok()?;
    let repo = data.parent().filter(|_| data.ends_with(".git"));
    repo.map(Path::to_path_buf)
}

fn remote_in(git: &Path, host: &str) -> Option<String> {
    remote_of(&fs::read_to_string(git.join("config")).ok()?, host)
}

fn remote_of(config: &str, host: &str) -> Option<String> {
    let mut in_remote = false;
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            in_remote = line.starts_with("[remote ");
        } else if in_remote
            && let Some((key, url)) = line.split_once('=')
            && key.trim() == "url"
            && let Some(name) = on_github(url.trim(), host)
        {
            return Some(name);
        }
    }
    None
}

/// `owner/name` if the address is on this host.
pub(super) fn on_github(url: &str, wanted: &str) -> Option<String> {
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        None => url.split_once(':')?,
    };
    let host = host.rsplit('@').next()?;
    // The second one is GitHub's address for SSH over the HTTPS port.
    let is_other_port = wanted == GITHUB && host.eq_ignore_ascii_case("ssh.github.com:443");
    if !(host.eq_ignore_ascii_case(wanted) || is_other_port) {
        return None;
    }
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    is_github_repo(path).then(|| path.to_string())
}
