//! Searches all that a commit or a push would take along, for something that nobody else
//! may read.
//!
//! It reads what Git has saved, not the folder: that is what goes out, and a file that was
//! deleted since is still in an earlier commit.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::blobs::next_object;
use super::call::Call;
use super::copy::see;
use super::error::GitError;
use super::files::{on_disk, stream};
use super::program::failure;
use super::repo::Commit;
use super::stand_in::StandIn;
use super::state::check_idle;
use super::tree::{Tree, tip_of};
use super::work_folder::{WorkFolder, WorkFolders};
use crate::clean::clean_lines;

/// Whether it is in this text.
pub type IsIn = Arc<dyn Fn(&[u8]) -> bool + Send + Sync>;

/// What has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// A file that no commit has yet, or where a link leads.
    File(PathBuf),
    /// The name of such a file or folder. It isn't told here, since it can't be shown.
    Name,
    /// The commit, or something that came with it.
    Commit(Commit),
}

impl WorkFolders {
    /// Searches what [`WorkFolders::commit_all`] would commit now, and all that the branch
    /// has and the remote hasn't, since the next push takes that along. The files are those
    /// of this tree, so commit only that one.
    ///
    /// Like [`WorkFolders::tree`], it takes over the commits of the agent first.
    pub async fn search_files(
        &self,
        folder: &WorkFolder,
        is_in: IsIn,
    ) -> Result<(Tree, Option<Held>), GitError> {
        let _lock = self.enter(folder).await?;
        check_idle(&folder.data()).await?;
        let (own, files) = self.look(folder).await?;
        let tip = tip_of(&own, folder).await?;
        let held = search_up_to(&own, &tip, Arc::clone(&is_in)).await?;
        if held.is_some() {
            return Ok((files.tree, held));
        }
        // In a merge that is open, most new files come from main.
        let main = &self.store.repo().default_branch;
        let main = self.store.tip(main).await?;
        let known = [tip].into_iter().chain(main);
        let known: String = known
            .map(|commit| format!("^{commit}^{{tree}}\n"))
            .collect();
        let list = own.list(format!("{}\n{known}", files.tree).as_bytes())?;
        let call = own.call(["rev-list", "--objects", "--stdin"]).input(list);
        let held = search(&own, call, files.objects.as_deref(), is_in).await?;
        Ok((files.tree, held))
    }

    /// Searches all that a push of this commit would send: each commit that the remote
    /// didn't have at the last fetch, with its message, its authors and its files.
    pub async fn search_commits(
        &self,
        folder: &WorkFolder,
        commit: &Commit,
        is_in: IsIn,
    ) -> Result<Option<Held>, GitError> {
        self.check(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        search_up_to(&own, commit, is_in).await
    }
}

async fn search_up_to(
    own: &StandIn<'_>,
    tip: &Commit,
    is_in: IsIn,
) -> Result<Option<Held>, GitError> {
    let list = own.list(format!("{tip}\n{}", own.without_known().await?).as_bytes())?;
    // The first commit that has something is the one that brought it.
    let call = own.call([
        "rev-list",
        "--objects",
        "--in-commit-order",
        "--topo-order",
        "--reverse",
        "--stdin",
    ]);
    search(own, call.input(list), None, is_in).await
}

/// Searches the objects that this call of `rev-list` names. What is below a commit came with
/// that one. `objects` is where those are that no commit has yet.
async fn search(
    own: &StandIn<'_>,
    call: Call,
    objects: Option<&Path>,
    is_in: IsIn,
) -> Result<Option<Held>, GitError> {
    let (list, answer) = own.answer_about_files(see(call.long(), objects)).await?;
    if answer.code != Some(0) {
        return Err(failure(&answer));
    }
    let lines = fs::read(&list).map_err(|error| GitError::file(&list, &error))?;
    let mut all = Vec::new();
    let mut ids = String::new();
    for line in lines.split(|byte| *byte == b'\n') {
        let mut parts = line.splitn(2, |byte| *byte == b' ');
        let id = String::from_utf8_lossy(parts.next().unwrap_or_default());
        if id.is_empty() {
            continue;
        }
        let id = Commit::parse(&id).ok_or_else(|| GitError::NoCommit(id.into()))?;
        ids.push_str(id.as_str());
        ids.push('\n');
        let path = OsStr::from_bytes(parts.next().unwrap_or_default());
        all.push((id, PathBuf::from(path)));
    }
    if all.is_empty() {
        return Ok(None);
    }
    let (file, output) = own.output(&uuid::Uuid::new_v4().to_string())?;
    let call = own.call(["cat-file", "--batch", "--buffer"]).long();
    let call = call.input(own.list(ids.as_bytes())?).output(output);
    own.ask(&see(call, objects)).await?;
    on_disk(move || {
        let mut source = stream(&file)?;
        let mut commit = None;
        for (id, path) in all {
            // Two letters stand for each byte.
            let hash = id.as_str().len() / 2;
            let (kind, content) = next_object(&mut source, &file)?;
            if kind == "commit" {
                commit = Some(id);
            }
            let is_tree = kind == "tree";
            let names = if is_tree {
                names_in(&content, hash)
            } else {
                Vec::new()
            };
            let in_name = has_name(&is_in, &path, &names);
            if in_name || is_in(&content) {
                return Ok(Some(match commit {
                    Some(commit) => Held::Commit(commit),
                    None if in_name || is_tree => Held::Name,
                    None => Held::File(path),
                }));
            }
        }
        Ok(None)
    })
    .await
}

/// Whether it is in this path, or in that of something in this folder. Git keeps each part of a
/// path by itself, and names a file only once if two have the same text.
fn has_name(is_in: &IsIn, path: &Path, names: &[&[u8]]) -> bool {
    let path = path.as_os_str().as_bytes();
    let mut paths = path.to_vec();
    for name in names {
        paths.push(b'\n');
        if !path.is_empty() {
            paths.extend([path, b"/"].concat());
        }
        paths.extend(*name);
    }
    // Whoever shows a name takes the invisible characters out first.
    is_in(&paths) || is_in(clean_lines(&String::from_utf8_lossy(&paths)).as_bytes())
}

/// The names in a folder as Git keeps it: the mode, a space, the name, a zero and the hash.
fn names_in(mut tree: &[u8], hash: usize) -> Vec<&[u8]> {
    let mut names = Vec::new();
    while let Some(end) = tree.iter().position(|byte| *byte == 0) {
        let mut parts = tree[..end].splitn(2, |byte| *byte == b' ');
        names.extend(parts.nth(1));
        tree = tree.get(end + 1 + hash..).unwrap_or_default();
    }
    names
}
