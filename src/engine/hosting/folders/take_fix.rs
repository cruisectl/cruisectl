//! Takes what an agent has made for a comment, as one commit. If that fails, the folder is
//! deleted, so no reason may send the user there.

use std::path::{Path, PathBuf};

use super::failure::failed;
use super::logins::is_in;
use super::{GitFolders, commit_of, sha, tree_of};
use crate::clean::clean;
use crate::domain::Sha;
use crate::domain::work::WorkPlace;
use crate::engine::fixes::Taken;
use crate::engine::works::Failure;
use crate::git::{AgreedFiles, GitError, Held, IsIn, Refused, Tree, WorkFolder, WorkFolders};

/// What the user can do about all that an agent has done wrong.
const TRY_AGAIN: &str = ", so there is no fix. Try again";

impl GitFolders {
    /// In the place of the fix.
    pub(super) async fn take(
        &self,
        fix: &WorkPlace,
        head: &Sha,
        message: &str,
    ) -> Result<Taken, Failure> {
        let head = commit_of(head)?;
        let (folders, folder) = self.open(fix).await?;
        let logins = self.read_logins(fix).await?;
        if logins.are_in_words(message) {
            return Err(no_fix(
                "Your login for agents is in the message of the commit",
            ));
        }
        let at = (&folders, &folder);
        let mut looked = search(at, is_in(&logins)).await;
        // It is said once. The work in there isn't in the files.
        let stash = match &looked {
            Err(stash @ GitError::Stash { .. }) => Some(stash.to_string()),
            _ => None,
        };
        if stash.is_some() {
            looked = search(at, is_in(&logins)).await;
        }
        let (tree, held) = looked.map_err(not_taken)?;
        if let Some(held) = held {
            return Err(has_login(&held));
        }
        let only = AgreedFiles {
            // Only the files that were searched may get into the commit.
            tested: Some(tree.clone()),
            ..AgreedFiles::default()
        };
        let committed = folders.commit_all(&folder, &head, message, &only).await;
        let committed = committed.map_err(not_taken)?;
        let left_out = &committed.left_out;
        if committed.commit.is_none() {
            if stash.is_some() {
                return Err(no_fix("The agent may have left its change in a Git stash"));
            }
            if !left_out.is_empty() {
                return Err(no_fix(format!(
                    "The agent has only made files that cruisectl commits for nobody, because \
                     they look like a key or a login, or Git can't have them: {}",
                    some_of(left_out.iter().map(PathBuf::as_path))
                )));
            }
        }
        let left_out = (!left_out.is_empty()).then(|| {
            format!(
                "Not in the fix, because it looks like a key or a login, or Git can't have it: {}.",
                some_of(left_out.iter().map(PathBuf::as_path))
            )
        });
        Ok(Taken {
            commit: committed.commit.as_ref().map(sha),
            tree: tree_of(&tree),
            to_know: left_out.into_iter().chain(stash).collect(),
        })
    }
}

async fn search(
    (folders, folder): (&WorkFolders, &WorkFolder),
    is_in: IsIn,
) -> Result<(Tree, Option<Held>), GitError> {
    folders.search_files(folder, is_in).await
}

fn no_fix(why: impl AsRef<str>) -> Failure {
    Failure {
        why: format!("{}{TRY_AGAIN}", why.as_ref()),
        again: true,
    }
}

/// Nothing of the login is told.
fn has_login(held: &Held) -> Failure {
    no_fix(match held {
        Held::File(path) => format!(
            "The agent has written your login for agents into {}",
            shown(path)
        ),
        Held::Name => "The agent has written your login for agents into the name of a file".into(),
        Held::Commit(_) => "The agent has written your login for agents into a commit".into(),
    })
}

fn not_taken(error: GitError) -> Failure {
    let GitError::Refused(why) = error else {
        return failed(error);
    };
    no_fix(match why {
        Refused::Markers(files) => format!(
            "The agent has left marks of a conflict in {}",
            some_of(
                &files
                    .iter()
                    .map(|file| shown(&file.path))
                    .collect::<Vec<_>>()
            )
        ),
        Refused::Doubts(files) => format!(
            "The agent has changed files that cruisectl doesn't commit without a look of yours, \
             such as very large ones: {}",
            some_of(
                &files
                    .iter()
                    .map(|file| shown(&file.path))
                    .collect::<Vec<_>>()
            )
        ),
        Refused::Given(_) => {
            "The agent has copied a file that Git ignores, and that can hold secrets".into()
        }
        Refused::FileTooBig(path) => {
            format!(
                "The agent has left {}, which is bigger than 100 MB",
                shown(&path)
            )
        }
        Refused::TooMuch => "The agent has changed files with more than 1 GB together".into(),
        Refused::NotTested | Refused::Touched(_) => {
            "The files were still changing after the agent had ended".into()
        }
        other => {
            tracing::warn!("a fix was refused: {other:?}");
            "The folder of the fix isn't as cruisectl has made it".into()
        }
    })
}

/// An agent can make a very long name.
fn shown(path: &Path) -> String {
    const LONGEST: usize = 100;
    clean(&path.to_string_lossy())
        .chars()
        .take(LONGEST)
        .collect()
}

/// The first ones, since an agent can make any number.
fn some_of<'a>(paths: impl ExactSizeIterator<Item = &'a Path>) -> String {
    const SHOWN: usize = 3;
    let more = paths.len().saturating_sub(SHOWN);
    let names: Vec<_> = paths.take(SHOWN).map(shown).collect();
    let names = names.join(", ");
    match more {
        0 => names,
        more => format!("{names} and {more} more"),
    }
}
