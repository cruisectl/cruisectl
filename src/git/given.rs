//! Files that Git ignores and that a work folder needs all the same, such as the settings
//! of tests.
//!
//! They often hold secrets, so:
//! - Only those that the user has named are copied, and only if Git ignores them on the
//!   main branch and in the work folder.
//! - None of them is a file with rules for Git, which could make it take the others.
//! - They are never an object of Git, and no error or log has what is in them.
//! - A list in the user's Git folder, which no agent sees, tells what was copied. It has only
//!   the IDs that the contents would have in Git. So a copy that somebody has changed is
//!   known and stays as it is.
//! - No commit or push takes one, see `kept_out.rs`.
//!
//! An agent may have put links into the work folder. None of them is followed.

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use super::differ::SUBMODULE;
use super::error::GitError;
use super::files::{is_missing, on_disk, private_folder};
use super::fresh::raw_ids;
use super::given_area::{Area, List, open, other_form};
use super::nested::READ_BY_GIT;
use super::not_given::WhyNot;
use super::originals::{Copy, START, copy_all, has_git};
use super::private::is_private;
use super::repo::Commit;
use super::rules::{ignored_in, ignored_now};
use super::stand_in::StandIn;
use super::status::{facts_and_path, paths_in};
use super::submodules::index;
use super::tree::tip_of;
use super::walk::Place;
use super::work_folder::{WorkFolder, WorkFolders};

/// What [`WorkFolders::give`] has done. Never has what is in the files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Given {
    /// All that were named. Whoever works in the folder can read them.
    pub files: Vec<GivenFile>,
    /// Copies from before that nobody names any more. They stay, because somebody has
    /// changed them, the original is gone, or the branch has them although main doesn't.
    pub left: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GivenFile {
    /// In the repo.
    pub path: PathBuf,
    /// Its name or its content looks like a key or a login. It can hold a secret without
    /// that.
    pub may_be_secret: bool,
    /// Another file was there that isn't a copy of ours, or not any more. It stays.
    pub is_other: bool,
}

/// Which files hold no secrets as far as the user knows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Harmless {
    /// They were told so about these names.
    Named(Vec<String>),
    /// All but these ones, of which they know that they may hold some.
    AllBut(Vec<String>),
    /// Those whose copies in the work folder look like that.
    #[default]
    AsCopied,
}

impl WorkFolders {
    /// Copies the files with these names from the user's folder of the repo, `from`, into the
    /// work folder: all of them, or none if that is [`GitError::NotGiven`]. After any other
    /// error, some can be there, and the next call goes on.
    ///
    /// Copies that nobody has changed become like the original again, or go if they aren't
    /// named any more. All other files stay. No agent may be running.
    pub async fn give(
        &self,
        folder: &WorkFolder,
        from: &Path,
        names: &[String],
    ) -> Result<Given, GitError> {
        let nothing = Harmless::Named(Vec::new());
        self.give_known(folder, from, names, &nothing).await
    }

    /// The same, but nothing at all is copied if one of the `harmless` files may hold a secret
    /// by now. That is [`GitError::NewSecret`].
    pub async fn give_known(
        &self,
        folder: &WorkFolder,
        from: &Path,
        names: &[String],
        harmless: &Harmless,
    ) -> Result<Given, GitError> {
        let _lock = self.enter(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let area = Area::new(folder);
        area.tidy().await?;
        let given = self
            .give_into(folder, &own, &area, (from, names), harmless)
            .await;
        // Also what was moved away by then is put back.
        area.tidy().await?;
        given
    }

    /// The same for the folder `copy`, which nobody ever commits from, such as one of
    /// [`WorkFolders::copy`]. Files that are there already stay.
    ///
    /// What runs in it can show the files to the agent of the work folder. So from then on they
    /// are kept out of its commits, as if they had been copied there. A name that Git doesn't
    /// ignore there is refused too: the file would be in the copy although the next commit
    /// doesn't have it.
    pub async fn give_copy(
        &self,
        folder: &WorkFolder,
        copy: &Path,
        from: &Path,
        names: &[String],
    ) -> Result<Given, GitError> {
        if names.is_empty() {
            return Ok(Given::default());
        }
        let _lock = self.enter(folder).await?;
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let area = Area::new(folder);
        area.tidy().await?;
        let given = self
            .give_into_copy(folder, &own, &area, copy, from, names)
            .await;
        area.tidy().await?;
        given
    }

    /// Whether the work folder has had the files with these names already, and if so, whether
    /// the copies are just these, and like the originals in `from`. `None` if one is new. A file
    /// of somebody else in its place isn't: that stays, so nobody gets to see the original.
    pub(super) async fn has_given(
        &self,
        folder: &WorkFolder,
        from: &Path,
        names: &[String],
    ) -> Result<Option<bool>, GitError> {
        let (paths, not) = paths_of(names);
        if !not.is_empty() {
            return Ok(None);
        }
        let own = StandIn::of_folder(&self.store, &folder.path).await?;
        let list = Area::new(folder).list().await?;
        let placed: HashSet<PathBuf> = list.placed().collect();
        let (ours, others): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|path| placed.contains(path));
        let named = ours.len();
        let (root, original) = (folder.path.clone(), from.to_path_buf());
        let (has_all, whole) = on_disk(move || {
            let here = open(&root)?;
            let has_all = others.iter().all(|path| here.has(path));
            // The next copy says what is wrong with one that isn't there.
            let whole = ours.iter().filter(|path| original.join(path).is_file());
            Ok((has_all, whole.cloned().collect::<Vec<_>>()))
        })
        .await?;
        if !has_all {
            return Ok(None);
        }
        let there: Vec<PathBuf> = whole.iter().map(|path| from.join(path)).collect();
        let ids = raw_ids(&own, &there).await?;
        let is_same = |(path, id): (&PathBuf, &String)| list.is_placed(path, id);
        // A copy that nobody names any more goes with the next one.
        let is_named = placed.len() == named;
        Ok(Some(is_named && whole.iter().zip(&ids).all(is_same)))
    }

    async fn give_into_copy(
        &self,
        folder: &WorkFolder,
        own: &StandIn<'_>,
        area: &Area,
        copy: &Path,
        from: &Path,
        names: &[String],
    ) -> Result<Given, GitError> {
        let tip = tip_of(own, folder).await?;
        let (mut paths, mut not) = paths_of(names);
        not.extend(self.not_only_here(folder, own, &tip, &paths).await?);
        let (root, new) = (copy.to_path_buf(), area.new.clone());
        let (paths, not, others) = on_disk(move || {
            let not = look_for_others(&root, &paths, not)?;
            let here = open(&root)?;
            let others: Vec<GivenFile> = paths
                .extract_if(.., |path| here.has(path))
                .map(|path| GivenFile {
                    may_be_secret: looks_private(&root, &path),
                    path,
                    is_other: true,
                })
                .collect();
            private_folder(&new)?;
            Ok((paths, not, others))
        })
        .await?;
        // Not from the user's folder into the copy at once: the file could be another one by
        // the time that its ID is known.
        let copies = copy_all(from, &paths, &area.new, not).await?;
        let before = area.list().await?;
        let mut list = before.clone();
        keep_out(own, area, &mut list, &copies).await?;
        if list != before {
            area.save(&list).await?;
        }
        copy_all(&area.new, &paths, copy, Vec::new()).await?;
        let copies = copies.into_iter().map(|copy| GivenFile {
            path: copy.path,
            may_be_secret: copy.may_be_secret,
            is_other: false,
        });
        Ok(Given {
            files: copies.chain(others).collect(),
            left: Vec::new(),
        })
    }

    async fn give_into(
        &self,
        folder: &WorkFolder,
        own: &StandIn<'_>,
        area: &Area,
        (from, names): (&Path, &[String]),
        harmless: &Harmless,
    ) -> Result<Given, GitError> {
        let before = area.list().await?;
        let mut list = before.clone();
        let tip = tip_of(own, folder).await?;
        let (paths, mut not) = paths_of(names);
        not.extend(self.not_only_here(folder, own, &tip, &paths).await?);
        let (root, new) = (area.root.clone(), area.new.clone());
        let (paths, not) = on_disk(move || {
            let not = look_for_others(&root, &paths, not)?;
            private_folder(&new)?;
            Ok((paths, not))
        })
        .await?;
        let copies = copy_all(from, &paths, &area.new, not).await?;
        let ids = keep_out(own, area, &mut list, &copies).await?;
        let mut secrets = Vec::new();
        for (copy, id) in copies.iter().zip(&ids) {
            if copy.may_be_secret && is_news(own, area, &before, (copy, id), harmless).await? {
                secrets.push(copy.path.clone());
            }
        }
        if !secrets.is_empty() {
            return Err(GitError::NewSecret(secrets));
        }
        for (copy, id) in copies.iter().zip(&ids) {
            list.announce(&copy.path, id);
        }
        // First, so that no copy is ever there without being on it.
        if list != before {
            area.save(&list).await?;
        }
        let announced = list.clone();
        let mut given = Given::default();
        for (copy, id) in copies.into_iter().zip(ids) {
            let is_ours = area.put(own, &announced, &copy, &id).await?;
            list.settle(&copy.path, &id, is_ours, &before);
            let may_be_secret = copy.may_be_secret || {
                let (root, path) = (folder.path.clone(), copy.path.clone());
                !is_ours && on_disk(move || Ok(looks_private(&root, &path))).await?
            };
            given.files.push(GivenFile {
                path: copy.path,
                may_be_secret,
                is_other: !is_ours,
            });
        }
        let mut old: Vec<PathBuf> = list.placed().collect();
        old.retain(|path| !paths.contains(path));
        let (in_repo, in_branch) = self.taken_by_git(own, &tip, &old).await?;
        for path in old {
            // To delete it would delete it in the repo with the next commit.
            if in_repo.contains(&path)
                || !in_branch.contains(&path) && area.drop(own, &announced, &path, from).await?
            {
                list.forget(&path);
            } else {
                given.left.push(path);
            }
        }
        if list != announced {
            area.save(&list).await?;
        }
        Ok(given)
    }

    /// The files that a commit could take, or that Git has already.
    ///
    /// Before it says that a rule is missing, it looks at the newest main branch. The user can
    /// change main in any way before they go on, so the next look at the folder does that too.
    async fn not_only_here(
        &self,
        folder: &WorkFolder,
        own: &StandIn<'_>,
        tip: &Commit,
        paths: &[PathBuf],
    ) -> Result<Vec<(PathBuf, WhyNot)>, GitError> {
        if paths.is_empty() {
            // Then nobody has to know main.
            return Ok(Vec::new());
        }
        if !self.store.rules.is_missing_in(&folder.path) {
            let not = Box::pin(self.not_given_by_git(own, tip, paths)).await?;
            if !not.iter().any(|(_, why)| why.is_about_rules()) {
                return Ok(not);
            }
        }
        self.store.rules.set_missing(&folder.path, true);
        let fetched = Box::pin(self.store.fetch()).await;
        fetched.map_err(|why| GitError::MainRules(Box::new(why)))?;
        let not = Box::pin(self.not_given_by_git(own, tip, paths)).await?;
        let is_missing = not.iter().any(|(_, why)| why.is_about_rules());
        self.store.rules.set_missing(&folder.path, is_missing);
        Ok(not)
    }

    /// The same, for the main branch as it was at the last fetch.
    async fn not_given_by_git(
        &self,
        own: &StandIn<'_>,
        tip: &Commit,
        paths: &[PathBuf],
    ) -> Result<Vec<(PathBuf, WhyNot)>, GitError> {
        let name = &self.store.repo().default_branch;
        let main = self.store.tip(name).await?;
        let main = main.ok_or_else(|| GitError::NoCommit(name.clone()))?;
        let (on_main, mut submodules) = in_commit(own, &main, paths).await?;
        let (in_tip, more) = in_commit(own, tip, paths).await?;
        submodules.extend(more);
        submodules.extend(index(own).await?.submodules);
        let staged = in_index(own, paths).await?;
        let ignored_on_main = ignored_in(own, &[&main], paths).await?;
        let ignored_here = ignored_now(own, &main, paths).await?;
        let why = |path: &PathBuf| {
            if path.ancestors().any(|part| submodules.contains(part)) {
                Some(WhyNot::Submodule)
            } else if on_main.contains(path) && staged.contains(path) {
                Some(WhyNot::Known)
            } else if on_main.contains(path) {
                Some(WhyNot::OnMain)
            } else if in_tip.contains(path) || staged.contains(path) {
                Some(WhyNot::InBranch)
            } else {
                match (ignored_on_main.contains(path), ignored_here.contains(path)) {
                    (true, true) => None,
                    (false, true) => Some(WhyNot::NotIgnoredOnMain),
                    (true, false) => Some(WhyNot::NotIgnoredHere),
                    (false, false) => Some(WhyNot::NotIgnored),
                }
            }
        };
        let not = paths
            .iter()
            .filter_map(|path| Some((path.clone(), why(path)?)));
        Ok(not.collect())
    }

    /// Those of these copies that are part of the repo by now, and those that only the branch
    /// or its index has.
    async fn taken_by_git(
        &self,
        own: &StandIn<'_>,
        tip: &Commit,
        paths: &[PathBuf],
    ) -> Result<(HashSet<PathBuf>, HashSet<PathBuf>), GitError> {
        let (mut in_branch, _) = in_commit(own, tip, paths).await?;
        in_branch.extend(in_index(own, paths).await?);
        let main = self.store.tip(&self.store.repo().default_branch).await?;
        let on_main = match main {
            Some(main) => in_commit(own, &main, paths).await?.0,
            None => HashSet::new(),
        };
        Ok(in_branch
            .into_iter()
            .partition(|path| on_main.contains(path)))
    }
}

/// Whether the user would be surprised that this file, which may hold a secret, gets into the
/// work folder. `list` has the copies that are there.
async fn is_news(
    own: &StandIn<'_>,
    area: &Area,
    list: &List,
    (copy, id): (&Copy, &str),
    harmless: &Harmless,
) -> Result<bool, GitError> {
    if !area.has_room(own, list, &copy.path, id).await? {
        return Ok(false);
    }
    let is_in = |names: &[String]| paths_of(names).0.contains(&copy.path);
    match harmless {
        Harmless::Named(names) => return Ok(is_in(names)),
        Harmless::AllBut(names) => return Ok(!is_in(names)),
        Harmless::AsCopied => {}
    }
    // The name alone says it, or it was there before.
    if is_private(&copy.path, b"") || list.is_placed(&copy.path, id) {
        return Ok(false);
    }
    let (root, path) = (area.root.clone(), copy.path.clone());
    // One that was deleted there tells nothing.
    on_disk(move || Ok(!open(&root)?.has(&path) || !looks_private(&root, &path))).await
}

/// Puts these new files, which are still in our own folder, on the list of what may never get
/// into a commit. Returns their IDs.
async fn keep_out(
    own: &StandIn<'_>,
    area: &Area,
    list: &mut List,
    copies: &[Copy],
) -> Result<Vec<String>, GitError> {
    let whole = copies.iter().map(|copy| area.new.join(&copy.path));
    let ids = raw_ids(own, &whole.collect::<Vec<PathBuf>>()).await?;
    for (copy, id) in copies.iter().zip(&ids) {
        list.keep_out(&copy.path, id);
        if let Some(id) = other_form(own, &area.new, &copy.path).await? {
            list.keep_out(&copy.path, &id);
        }
    }
    Ok(ids)
}

/// The names as paths, each once, and those that can't be in a repo.
fn paths_of(names: &[String]) -> (Vec<PathBuf>, Vec<(PathBuf, WhyNot)>) {
    let (mut paths, mut not) = (Vec::new(), Vec::new());
    for name in names {
        let parts = Path::new(name)
            .components()
            .filter(|part| *part != Component::CurDir);
        let path: PathBuf = parts.clone().collect();
        let is_plain = parts
            .clone()
            .all(|part| matches!(part, Component::Normal(_)));
        if !is_plain || path.as_os_str().is_empty() || has_git(&path) {
            let outside = (PathBuf::from(name), WhyNot::Outside);
            if !not.contains(&outside) {
                not.push(outside);
            }
        } else if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let rules = paths.iter().filter(|path| has_rules(path));
    not.extend(rules.map(|path| (path.clone(), WhyNot::Rules)));
    (paths, not)
}

fn has_rules(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default();
    READ_BY_GIT
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

/// Those that this commit has, and the submodules at these paths or above them.
async fn in_commit(
    own: &StandIn<'_>,
    commit: &Commit,
    paths: &[PathBuf],
) -> Result<(HashSet<PathBuf>, HashSet<PathBuf>), GitError> {
    let (mut known, mut submodules) = (HashSet::new(), HashSet::new());
    if paths.is_empty() {
        // Git would name all files.
        return Ok((known, submodules));
    }
    // Git doesn't look into a submodule, so it only names one that is asked for.
    let ways = paths.iter().flat_map(|path| path.ancestors());
    let ways: BTreeSet<&Path> = ways.filter(|way| !way.as_os_str().is_empty()).collect();
    let call = own.words(&["ls-tree", "-z", commit.as_str()]);
    let call = ways
        .into_iter()
        .fold(call, |call, way| call.path(literal(way)));
    let list = own.ask(&call.long()).await?;
    for line in list
        .split(|byte| *byte == 0)
        .filter(|line| !line.is_empty())
    {
        let (facts, path) = facts_and_path(line)?;
        if facts.starts_with(SUBMODULE.as_bytes()) {
            submodules.insert(path.clone());
        }
        known.insert(path);
    }
    Ok((known, submodules))
}

/// Those that Git was told to take into the next commit, or that are still in it.
async fn in_index(own: &StandIn<'_>, paths: &[PathBuf]) -> Result<HashSet<PathBuf>, GitError> {
    if paths.is_empty() {
        return Ok(HashSet::new());
    }
    let call = own.words(&["ls-files", "-z", "--cached", "--"]);
    let call = paths
        .iter()
        .fold(call, |call, path| call.path(literal(path)));
    Ok(paths_in(&own.ask(&call.long()).await?).collect())
}

/// No sign in a name is a pattern.
fn literal(path: &Path) -> OsString {
    let mut word = OsString::from(":(literal)");
    word.push(path);
    word
}

/// Adds the files that can't be copied because of what is in the folder at `root`.
fn look_for_others(
    root: &Path,
    paths: &[PathBuf],
    mut not: Vec<(PathBuf, WhyNot)>,
) -> Result<Vec<(PathBuf, WhyNot)>, GitError> {
    let here = open(root)?;
    for (path, why) in &mut not {
        if here.has(path) {
            *why = why.already_there();
        }
    }
    for path in paths {
        if !not.iter().any(|(other, _)| other == path) && is_blocked(&here, root, path)? {
            not.push((path.clone(), WhyNot::InTheWay));
        }
    }
    Ok(not)
}

/// Whether no file can be at this path, since something else is there or above.
fn is_blocked(here: &Place, root: &Path, path: &Path) -> Result<bool, GitError> {
    let mut way: Vec<&Path> = path
        .ancestors()
        .filter(|part| !part.as_os_str().is_empty())
        .collect();
    // From the top, or a link would only be an error of what is below.
    way.reverse();
    for part in way {
        match here.entry(part) {
            Ok(entry) if part == path => return Ok(!entry.is_file),
            Ok(entry) if entry.is_folder => {}
            Ok(_) => return Ok(true),
            Err(error) if is_missing(&error) => return Ok(false),
            Err(error) => return Err(GitError::file(root.join(part), &error)),
        }
    }
    Ok(false)
}

/// Whether this file in the folder looks like a key or a login. Also if nobody can read it.
/// It reads from the disk.
pub fn looks_private(root: &Path, path: &Path) -> bool {
    let start = Place::open(root).and_then(|here| here.start_of(path, START));
    start.map_or(true, |start| is_private(path, &start))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_file_that_nobody_can_read_may_be_secret() {
        let folder = tempfile::tempdir().expect("a folder");
        assert!(looks_private(folder.path(), Path::new("run.log")));
        fs::write(folder.path().join("run.log"), "log\n").expect("write");
        assert!(!looks_private(folder.path(), Path::new("run.log")));
    }
}
