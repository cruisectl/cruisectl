//! Finds a file of a pull request for the user's own editor: theirs if it is the same one,
//! or else a copy that can only be read.

use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use tokio::sync::OnceCell;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::Engine;
use super::create::on_disk;
use super::hosting::{ReadSettings, Reader};
use crate::clean::clean;
use crate::domain::{FileWish, FoundFile, Sha};
use crate::files;
use crate::git::Git;
use crate::github::tidy_code;
use crate::ports::NOT_HERE;

/// In the folder for our data.
const COPIES: &str = "read-only";
/// How long a copy stays. The user can still have it open.
const COPY_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const CLEAN_EVERY: Duration = Duration::from_secs(60 * 60);
/// How long the folders of the user may take. After that, a copy does.
const FOLDERS_LIMIT: Duration = Duration::from_secs(10);
/// No code is that long, and an editor would hang.
const LARGEST: u64 = 20 * 1024 * 1024;

const NO_TEXT: &str = "This file is no text, so an editor can't show it. Open it in the browser.";
const OTHER_TEXT: &str = "GitHub has another text in this line than the changes show, so the file \
                          wasn't opened. Open it in the browser.";
const ODD_PATH: &str = "This file has a name that can't be opened from here. Open it in the \
                        browser.";

/// Why the file of the user isn't the one that they see. The later ones say more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum NotTheirs {
    Demo,
    NoFolder,
    Unknown,
    OtherCommit,
    OtherLine,
}

impl NotTheirs {
    fn text(self, repo: &str) -> String {
        let repo = clean(repo);
        match self {
            Self::Demo => "the demo has no folders of yours".into(),
            Self::NoFolder => format!("your settings have no folder for {repo}"),
            Self::Unknown => format!("your folder of {repo} can't be read right now"),
            Self::OtherCommit => format!("your folder of {repo} is at another commit"),
            Self::OtherLine => format!("the file in your folder of {repo} was changed there"),
        }
    }
}

/// Where files for the editor are.
pub struct CodeFiles {
    copies: PathBuf,
    /// `None` in the demo, which has nothing to do with the user's repos.
    settings: Option<Reader>,
    git: OnceCell<Git>,
}

impl CodeFiles {
    pub fn new(data_dir: &Path, settings: Option<ReadSettings>) -> Self {
        Self {
            copies: data_dir.join(COPIES),
            settings: settings.map(Reader::new),
            git: OnceCell::new(),
        }
    }

    #[cfg(test)]
    fn with_git(self, git: Git) -> Self {
        Self {
            git: OnceCell::new_with(Some(git)),
            ..self
        }
    }

    /// Runs as long as the engine does.
    pub async fn keep_removing_old_copies(&self) {
        loop {
            self.remove_copies(COPY_AGE).await;
            sleep(CLEAN_EVERY).await;
        }
    }

    /// GitHub's texts go when the user logs out there.
    pub async fn remove_all_copies(&self) {
        self.remove_copies(Duration::ZERO).await;
    }

    async fn remove_copies(&self, age: Duration) {
        let copies = self.copies.clone();
        // The next time tries again.
        let _ = on_disk(move || remove_old(&copies, age)).await;
    }

    async fn of_user(&self, wish: &FileWish) -> Result<FoundFile, NotTheirs> {
        let settings = self.settings.as_ref().ok_or(NotTheirs::Demo)?;
        let read = settings.read(false).await;
        let (config, _) = read.map_err(|_| NotTheirs::Unknown)?;
        let is_same = |name: &String| name.eq_ignore_ascii_case(&wish.pr.repo);
        let repos = config.repos.into_iter();
        let mut repos = repos.filter(|repo| repo.github.as_ref().is_some_and(is_same));
        let first = repos.next().ok_or(NotTheirs::NoFolder)?;
        let git = self.git.get_or_try_init(Git::find).await;
        let git = git.map_err(|_| NotTheirs::Unknown)?;
        let mut why = NotTheirs::NoFolder;
        for repo in [first].into_iter().chain(repos) {
            let Ok(folders) = git.worktrees(&repo.path).await else {
                why = why.max(NotTheirs::Unknown);
                continue;
            };
            why = why.max(NotTheirs::OtherCommit);
            let same = folders.into_iter();
            let same = same.filter(|(_, commit)| commit.as_str() == wish.head.0);
            for (folder, _) in same {
                let wish = wish.clone();
                let found = on_disk(move || in_folder(&folder, &wish)).await;
                match found.unwrap_or(Err(NotTheirs::Unknown)) {
                    Ok(found) => return Ok(found),
                    Err(other) => why = why.max(other),
                }
            }
        }
        Err(why)
    }

    async fn copy(
        &self,
        wish: &FileWish,
        bytes: Vec<u8>,
        why: NotTheirs,
    ) -> Result<FoundFile, String> {
        let (copies, path) = (self.copies.clone(), PathBuf::from(&wish.path));
        let short = short(&wish.head);
        let name = format!("{short}-{}", Uuid::new_v4());
        let written = on_disk(move || {
            // The next one tries again.
            let _ = remove_old(&copies, COPY_AGE);
            write_copy(&copies, &name, &path, &bytes)
        });
        let path = written.await?.map_err(|error| {
            format!(
                "Could not write a copy of the file: {}. Check the disk space, then try again.",
                error.kind()
            )
        })?;
        let why = why.text(&wish.pr.repo);
        Ok(FoundFile {
            path: path.to_str().ok_or(ODD_PATH)?.into(),
            line: wish.line,
            copy: Some(format!(
                "This is a read-only copy of commit {short}, because {why}."
            )),
        })
    }
}

impl Engine {
    /// The error is for the user.
    pub async fn open_file(&self, wish: FileWish) -> Result<FoundFile, String> {
        let files = self.code_files().ok_or(NOT_HERE)?;
        if !is_inside(&wish.path) {
            return Err(ODD_PATH.into());
        }
        let theirs = timeout(FOLDERS_LIMIT, files.of_user(&wish)).await;
        let why = match theirs.unwrap_or(Err(NotTheirs::Unknown)) {
            Ok(found) => return Ok(found),
            Err(why) => why,
        };
        let github = self.ports().github.clone();
        let asked = wish.clone();
        let login = *self.github_logins().borrow();
        let ask = async move { github.file_at(&asked.pr, &asked.head, &asked.path).await };
        let bytes = self.ask_github_for_user(login, ask).await?;
        if bytes.contains(&0) {
            return Err(NO_TEXT.into());
        }
        if !is_as_shown(&bytes, &wish) {
            return Err(OTHER_TEXT.into());
        }
        files.copy(&wish, bytes, why).await
    }
}

/// Whether this path from GitHub surely names something below a folder that Git keeps.
fn is_inside(path: &str) -> bool {
    let is_name = |part: Component| match part {
        Component::Normal(name) => !name.eq_ignore_ascii_case(".git"),
        _ => false,
    };
    let mut parts = Path::new(path).components();
    !path.is_empty() && !path.contains('\0') && parts.all(is_name)
}

/// The file in a folder of the user that is at the commit. They can have changed it.
fn in_folder(folder: &Path, wish: &FileWish) -> Result<FoundFile, NotTheirs> {
    let file = read_inside(folder, &wish.path);
    let (path, text) = file.map_err(|_| NotTheirs::OtherLine)?;
    let line = place_of(&text, wish).ok_or(NotTheirs::OtherLine)?;
    Ok(FoundFile {
        path: path.to_str().ok_or(NotTheirs::OtherLine)?.into(),
        line,
        copy: None,
    })
}

/// A link may not lead out of the folder: whoever wrote the pull request can have made it.
fn read_inside(folder: &Path, path: &str) -> io::Result<(PathBuf, Vec<u8>)> {
    let folder = folder.canonicalize()?;
    let file = folder.join(path).canonicalize()?;
    let size = file.metadata()?;
    if !file.starts_with(&folder) || !size.is_file() || size.len() > LARGEST {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut text = Vec::new();
    File::open(&file)?.take(LARGEST).read_to_end(&mut text)?;
    if text.contains(&0) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((file, text))
}

/// The numbers of the lines that say this in the changes.
fn lines_with(text: &[u8], wanted: &str) -> impl Iterator<Item = u32> {
    let lines = text.split(|byte| *byte == b'\n').zip(1..);
    let same = lines.filter(move |(line, _)| {
        // The changes don't have it either.
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        tidy_code(&String::from_utf8_lossy(line)) == wanted
    });
    same.map(|(_, number)| number)
}

/// Where the line is now. Changes above it can have moved it.
fn place_of(text: &[u8], wish: &FileWish) -> Option<u32> {
    let Some(wanted) = &wish.text else {
        return Some(wish.line);
    };
    let same: Vec<_> = lines_with(text, wanted).collect();
    if same.contains(&wish.line) {
        return Some(wish.line);
    }
    // An empty line or a bracket somewhere else says nothing, and neither does one of
    // several that read the same.
    let is_telling = wanted.chars().filter(|c| c.is_alphanumeric()).count() > 3;
    match same[..] {
        [moved] if is_telling => Some(moved),
        _ => None,
    }
}

/// Whether the file from GitHub has the line that the user sees. In another encoding, GitHub
/// may have shown its signs differently.
fn is_as_shown(text: &[u8], wish: &FileWish) -> bool {
    let Some(wanted) = &wish.text else {
        return true;
    };
    std::str::from_utf8(text).is_err() || lines_with(text, wanted).any(|line| line == wish.line)
}

fn short(commit: &Sha) -> String {
    let letters = commit.0.chars().filter(char::is_ascii_alphanumeric);
    letters.take(7).collect()
}

fn write_copy(copies: &Path, name: &str, path: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let folder = copies.join(name);
    let mut private = DirBuilder::new();
    private.recursive(true).mode(0o700).create(&folder)?;
    let file = folder.join(path.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    files::create(&file, bytes)?;
    fs::set_permissions(&file, Permissions::from_mode(0o400))?;
    Ok(file)
}

/// The same as the engine does at a logout, for when none is running.
pub fn remove_all_copies(data_dir: &Path) -> io::Result<()> {
    remove_old(&data_dir.join(COPIES), Duration::ZERO)
}

/// Deletes only what [`write_copy`] has made. An error doesn't keep it from the rest.
fn remove_old(copies: &Path, age: Duration) -> io::Result<()> {
    let entries = match fs::read_dir(copies) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    let mut result = Ok(());
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let id = name.to_str().and_then(|name| name.split_once('-'));
        let is_ours = id.is_some_and(|(_, id)| Uuid::try_parse(id).is_ok());
        let made = entry.metadata().and_then(|metadata| metadata.modified());
        let is_old = made.is_ok_and(|at| at.elapsed().is_ok_and(|elapsed| elapsed >= age));
        // A clock that was changed must not keep any if all have to go.
        if is_ours && (is_old || age.is_zero()) {
            result = result.and(fs::remove_dir_all(entry.path()));
        }
    }
    result
}

#[cfg(test)]
mod tests;
