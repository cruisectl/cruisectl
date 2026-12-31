//! The list of what was put aside, and a look into one of them.

use std::cell::{Cell, RefCell};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

use jiff::Timestamp;

use super::*;
use crate::domain::put_aside::{
    AsideCommit, AsideDeletion, AsideEntry, AsideFiles, AsideId, AsideKind, AsideList, AsideMark,
    FirstOf, OnlyAside, PutBack, RescuedWork,
};
use crate::engine::hosting::AsideFolders;
use crate::engine::hosting::folders::beside::Beside;
use crate::engine::hosting::folders::put_aside::{
    GONE, MOVED, NO_STORE, not_deleted, only_aside, rescued_work,
};
use crate::git::stops::watch;
use crate::git::{
    Commit, Created, GitError, LeftBehind, LostCommit, OnlyThere, OpenFiles, Rescued, StagedFile,
    Trashed,
};

const TWO_WEEKS: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// In milliseconds. Its name in a folder is as Git's part of cruisectl writes it.
const SINCE: i64 = 1_767_225_600_000;

impl Site {
    async fn git_folders(&self) -> WorkFolders {
        let remote = self.world.path("shop/pay");
        let repo = Repo {
            address: Address::parse(remote.to_str().expect("text")).expect("address"),
            ..self.world.repo.clone()
        };
        let store = Store::open(self.world.git.clone(), &self.world.path("works"), &repo).await;
        WorkFolders::new(store.expect("open"))
    }

    /// A work folder whose commit is at the remote, and that was removed then.
    async fn removed(&self) -> Trashed {
        let base = self.make().await;
        self.write("new.rs", "new\n").await;
        let commit = self.commit(&base).await;
        let pushed = self.folders.push(&place(), &commit).await;
        pushed.expect("push");
        let folders = self.git_folders().await;
        let folder = folders
            .find(BRANCH)
            .await
            .expect("a look")
            .expect("a folder");
        let removed = folders.remove(&folder, &Agreed::default(), None).await;
        removed.expect("remove")
    }

    /// The old Git folder of an agent, with nothing in it.
    fn old_agent(&self, repo: &str, name: &str) -> PathBuf {
        let path = self.world.path("works/git/old").join(repo).join(name);
        fs::create_dir_all(&path).expect("folder");
        path
    }

    async fn list(&self) -> AsideList {
        self.folders.put_aside().await.expect("a list")
    }

    async fn only(&self, id: &AsideId) -> Result<OnlyAside, Failure> {
        self.folders.only_aside(id).await
    }
}

fn unread(list: &AsideList) -> Vec<(&str, &str)> {
    let unread = list.unread.iter();
    unread.map(|one| (&*one.path, &*one.why)).collect()
}

#[tokio::test]
async fn without_anything_put_aside_the_list_is_empty() {
    let site = Site::new().await;
    assert_eq!(site.list().await, AsideList::default());
    site.make().await;
    assert_eq!(site.list().await, AsideList::default());
    // The clean-up leaves the folder of a repo, also of one that the user has taken out since.
    for repo in ["shop/pay", "shop/old"] {
        let folder = site.world.path("works/trash").join(repo);
        fs::create_dir_all(folder).expect("folder");
    }
    assert_eq!(site.list().await, AsideList::default());
}

#[tokio::test]
async fn a_removed_work_folder_is_in_the_list_with_its_dates() {
    let site = Site::new().await;
    let trashed = site.removed().await;

    let list = site.list().await;

    assert_eq!(list.unread, []);
    let [entry] = &list.entries[..] else {
        panic!("one entry: {list:?}");
    };
    assert_eq!(entry.id.repo, "shop/pay");
    assert_eq!(entry.id.kind, AsideKind::WorkFolder);
    assert_eq!(entry.branch, BRANCH);
    assert_eq!(entry.since, trashed.since);
    assert_eq!(entry.stays_until, Some(trashed.since + TWO_WEEKS));
    assert_eq!(entry.path, trashed.path.display().to_string());
    let only = site.only(&entry.id).await.expect("a look");
    assert!(only.is_empty(), "{only:?}");
}

#[tokio::test]
async fn a_look_names_what_nobody_else_has() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let git = |words: &[&str]| site.world.git_in(&trashed.path, words);
    fs::write(trashed.path.join("late.rs"), "late").expect("write");
    git(&["add", "late.rs"]);
    git(&["commit", "--quiet", "-m", "late"]);
    fs::write(trashed.path.join("new.rs"), "changed").expect("write");
    fs::write(trashed.path.join("open.rs"), "open").expect("write");
    let id = site.list().await.entries[0].id.clone();

    let only = site.only(&id).await.expect("a look");

    assert!(!only.is_empty());
    assert_eq!(only.own.total, 1);
    assert_eq!(only.own.first[0].title, "late");
    let late = site.world.commit_of(&trashed.path, "HEAD").to_string();
    assert_eq!(only.own.first[0].id, Sha(late));
    let files = only.files.expect("files");
    assert_eq!(
        (&*files.changed.first, files.changed.total),
        (&["new.rs".into()][..], 1)
    );
    assert_eq!(
        (&*files.new.first, files.new.total),
        (&["open.rs".into()][..], 1)
    );
    assert!(files.ignored.is_empty());
}

/// Whoever has a folder with thousands of files reads the first ones and the number.
#[tokio::test]
async fn a_long_list_is_cut_and_says_how_long_it_is() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    for number in 0..250 {
        let name = format!("{number}.rs");
        fs::write(trashed.path.join(name), "").expect("write");
    }
    let id = site.list().await.entries[0].id.clone();

    let files = site.only(&id).await.expect("a look").files.expect("files");

    assert_eq!((files.new.first.len(), files.new.total), (200, 250));
}

#[tokio::test]
async fn an_old_git_folder_of_an_agent_is_in_the_list_with_its_dates() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    // Later than the folder that was just removed.
    let since = trashed.since.as_millisecond() + 1;
    site.old_agent("shop/pay", &format!("{since}~plain"));

    let list = site.list().await;

    let entries = list.entries.iter();
    let kinds: Vec<_> = entries
        .map(|entry| (entry.id.kind, &*entry.branch))
        .collect();
    let newest_first = [
        (AsideKind::AgentGit, "plain"),
        (AsideKind::WorkFolder, BRANCH),
    ];
    assert_eq!(kinds, newest_first, "{list:?}");
    assert_eq!(
        list.entries[0].stays_until,
        Some(list.entries[0].since + TWO_WEEKS)
    );
}

/// Only the user's settings are gone, not the work.
#[tokio::test]
async fn a_repo_that_is_no_longer_in_the_settings_stays_in_the_list() {
    let site = Site::new().await;
    site.removed().await;
    let before = site.list().await;
    site.write_settings(String::new());

    assert_eq!(before.entries.len(), 1);
    assert_eq!(site.list().await, before);
    // As the engine asks. There is no work that could be dropped.
    let folders = Beside::new(site.next());
    let look = folders.only_aside(&before.entries[0].id).await;
    let why =
        "Your settings have no repo shop/pay any more, or its folder is missing. Bring it back";
    assert_eq!(look, Err(question(why)));
}

/// The settings go to the folders of all repos, and any of them can be on a disk that hangs.
#[tokio::test]
async fn the_list_does_not_ask_the_settings() {
    let site = Site::new().await;
    site.removed().await;
    let folders = folders_with(&site.world, || panic!("nobody may ask"));

    let list = folders.put_aside().await.expect("a list");

    assert_eq!(list, site.list().await);
    assert_eq!(list.entries.len(), 1);
}

#[tokio::test]
async fn a_repo_with_another_address_stays_in_the_list_and_a_look_says_what_to_do() {
    let site = Site::new().await;
    site.removed().await;
    let before = site.list().await;
    let id = &before.entries[0].id;
    fs::create_dir(site.world.path("ssh")).expect("folder");
    symlink(site.world.path("remote"), site.world.path("ssh/pay")).expect("link");

    site.set_remote("ssh/pay");

    assert_eq!(site.list().await, before);
    assert_eq!(site.only(id).await, Err(question(MOVED)));
    site.set_remote("shop/pay");
    assert!(site.only(id).await.expect("a look").is_empty());
}

#[tokio::test]
async fn what_nobody_knows_there_is_named() {
    let site = Site::new().await;
    site.make().await;
    let strange = site.old_agent("shop/pay", "strange");
    let bad = site.old_agent("shop/a repo", &format!("{SINCE}~plain"));
    let file = site.world.path("works/git/old/notes.txt");
    fs::write(&file, "notes").expect("write");

    let list = site.list().await;

    assert_eq!(list.entries, []);
    let mut paths: Vec<_> = unread(&list).into_iter().map(|(path, _)| path).collect();
    paths.sort_unstable();
    let bad = bad.parent().expect("a folder");
    let mut named = [&*strange, bad, &file].map(|path| path.display().to_string());
    named.sort_unstable();
    assert_eq!(paths, named, "{list:?}");
}

#[tokio::test]
async fn a_place_that_nobody_may_open_is_named() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let top = site.world.path("works/trash");
    let close = |mode| fs::set_permissions(&top, fs::Permissions::from_mode(mode)).expect("set");
    close(0o000);
    let list = site.list().await;
    close(0o700);

    let top = top.display().to_string();
    assert_eq!(
        unread(&list),
        [(&*top, "Could not open it: permission denied.")],
        "{trashed:?}"
    );
}

/// Whatever is there, the list must not look empty.
#[tokio::test]
async fn a_place_that_is_no_folder_is_named() {
    let site = Site::new().await;
    fs::create_dir_all(site.world.path("works/git")).expect("folder");
    for name in ["works/trash", "works/git/old", "works/agents"] {
        fs::write(site.world.path(name), "").expect("write");
    }

    let list = site.list().await;

    let whys: Vec<_> = unread(&list).into_iter().map(|(_, why)| why).collect();
    assert_eq!(whys, ["Could not open it: not a directory."; 3]);
}

/// Somebody can have moved it to another disk, which isn't connected now.
#[tokio::test]
async fn a_link_that_leads_nowhere_is_not_an_empty_list() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let id = site.list().await.entries[0].id.clone();
    fs::remove_dir_all(site.world.path("works/git/old")).ok();
    let mut named = Vec::new();
    for name in ["works/trash", "works/git/old"] {
        let place = site.world.path(name);
        if place.exists() {
            fs::rename(&place, site.world.path("away")).expect("rename");
        }
        symlink("/not/there", &place).expect("link");
        named.push(place.display().to_string());
    }

    let list = site.list().await;

    let why = "Could not open it: entity not found.";
    assert_eq!(unread(&list), [(&*named[0], why), (&*named[1], why)]);
    let error = site.only(&id).await.expect_err("nobody can look");
    assert_ne!(error, question(GONE), "{trashed:?}");
}

/// The Git data of a repo can be lost while its work folders are still there.
#[tokio::test]
async fn without_git_data_the_entries_stay_and_a_look_says_what_to_do() {
    let site = Site::new().await;
    site.removed().await;
    let before = site.list().await;
    let stores = site.world.path("works/git/stores");
    fs::rename(&stores, site.world.path("away")).expect("rename");

    assert_eq!(site.list().await, before);
    let found = site.only(&before.entries[0].id).await;

    assert_eq!(found, Err(question(NO_STORE)));
    // The next work there links it again.
    site.folders.linked.folders("shop/pay").await.expect("link");
    let only = site.only(&before.entries[0].id).await;
    assert!(only.expect("a look").is_empty());
}

/// "It isn't there any more" would be wrong, and the user would give it up.
#[tokio::test]
async fn what_can_not_be_read_any_more_is_not_called_gone() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let id = site.list().await.entries[0].id.clone();
    let place = trashed.path.parent().expect("a folder");
    let away = site.world.path("away");
    fs::rename(place, &away).expect("rename");
    fs::write(place, "").expect("write");
    let no_place = site.only(&id).await.expect_err("no folder");
    fs::remove_file(place).expect("remove");
    fs::rename(&away, place).expect("rename");
    let strange = AsideId {
        folder: "strange".into(),
        ..id
    };
    fs::create_dir(place.join("strange")).expect("folder");
    let no_name = site.only(&strange).await.expect_err("no branch");

    assert!(no_place.why.contains("directory"), "{no_place:?}");
    assert!(no_name.why.contains("strange"), "{no_name:?}");
}

#[tokio::test]
#[cfg_attr(target_os = "macos", ignore = "macOS has no such names")]
async fn a_repo_whose_name_is_no_text_is_named() {
    let site = Site::new().await;
    let name = OsStr::from_bytes(b"pay\xff");
    let place = site.world.path("works/trash/shop").join(name);
    fs::create_dir_all(place.join(format!("{SINCE}~plain"))).expect("folder");

    let list = site.list().await;

    assert_eq!(list.entries, []);
    let place = place.display().to_string();
    assert_eq!(unread(&list), [(&*place, "Its name is no text.")]);
}

/// Git would obey the settings of the other repo, so nobody asks it about the files.
#[tokio::test]
async fn a_look_does_not_take_what_nobody_asked_for_nothing() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let id = site.list().await.entries[0].id.clone();
    let nested = trashed.path.join("nested");
    fs::create_dir(&nested).expect("folder");
    site.world.git_in(&nested, &["init", "--quiet"]);

    let only = site.only(&id).await.expect("a look");

    assert_eq!(only.files, None);
    assert_eq!(only.repos.first, ["nested/.git"]);
    assert!(!only.is_empty());
    fs::remove_dir_all(&nested).expect("remove");
    let deep: PathBuf = std::iter::repeat_n("d", 210).collect();
    fs::create_dir_all(trashed.path.join(deep)).expect("folders");
    let only = site.only(&id).await.expect("a look");
    assert_eq!((only.files.clone(), only.too_deep.total), (None, 1));
    assert!(!only.is_empty());
}

fn one<T>(one: T) -> FirstOf<T> {
    FirstOf {
        first: vec![one],
        total: 1,
    }
}

#[test]
fn every_part_of_what_is_only_there_is_shown() {
    let lost = |id: &str, title: &str| LostCommit {
        id: Commit::parse(&id.repeat(40)).expect("an id"),
        title: title.into(),
        date: Some(Timestamp::UNIX_EPOCH),
        is_amended: title == "own",
    };
    let staged = StagedFile {
        id: Commit::parse(&"c".repeat(40)).expect("an id"),
        path: "staged".into(),
    };
    let only = only_aside(&OnlyThere {
        own: vec![lost("a", "own")],
        agent: LeftBehind {
            commits: vec![lost("b", "agent")],
            staged: vec![staged],
        },
        files: Some(OpenFiles {
            changed: vec!["changed".into()],
            new: vec!["new".into()],
            ignored: vec!["ignored".into()],
        }),
        repos: vec!["repo".into()],
        too_deep: vec!["deep".into()],
    });

    let commit = |id: &str, title: &str| AsideCommit {
        id: Sha(id.repeat(40)),
        title: title.into(),
        date: Some(Timestamp::UNIX_EPOCH),
        is_amended: title == "own",
    };
    let shown = OnlyAside {
        own: one(commit("a", "own")),
        agent: one(commit("b", "agent")),
        staged: one("staged".into()),
        files: Some(AsideFiles {
            changed: one("changed".into()),
            new: one("new".into()),
            ignored: one("ignored".into()),
        }),
        repos: one("repo".into()),
        too_deep: one("deep".into()),
    };
    assert_eq!(only, shown);
}

/// Everybody who works on a repo can choose such names, and they end up in the terminal.
#[tokio::test]
async fn nothing_in_a_name_can_hide_or_control_what_is_shown() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let git = |words: &[&str]| site.world.git_in(&trashed.path, words);
    fs::write(trashed.path.join("late\u{1b}[2J.rs"), "late").expect("write");
    git(&["add", "."]);
    let title = format!("late\u{202e}{}", "x".repeat(400));
    git(&["commit", "--quiet", "-m", &title]);
    fs::write(trashed.path.join("open\u{202e}.rs"), "open").expect("write");
    site.old_agent("shop/pay", &format!("{SINCE}~pl\u{202e}ain"));
    site.old_agent("shop/pay", "str\u{202e}ange");

    let list = site.list().await;
    let is_folder = |entry: &&AsideEntry| entry.id.kind == AsideKind::WorkFolder;
    let folder = list.entries.iter().find(is_folder).expect("an entry");
    let only = site.only(&folder.id).await.expect("a look");

    let title = &only.own.first[0].title;
    assert!(
        title.starts_with("latexx") && title.chars().count() <= 201,
        "{title}"
    );
    let entries = list.entries.iter();
    let named = entries.flat_map(|entry| [&entry.branch, &entry.path]);
    let unread = list.unread.iter().flat_map(|one| [&one.path, &one.why]);
    let files = only.files.as_ref().expect("files").new.first.iter();
    let all: Vec<_> = named.chain(unread).chain(files).chain([title]).collect();
    assert!(all.len() >= 8, "{all:?}");
    assert!(all.iter().all(|text| clean(text) == **text), "{all:?}");
}

/// It can be put back or deleted while the list is open, and nobody may look elsewhere.
#[tokio::test]
async fn what_is_not_there_any_more_is_an_error() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let id = site.list().await.entries[0].id.clone();
    let gone = || question(GONE);
    for folder in ["..", "", "../../../repo"] {
        let other = AsideId {
            folder: folder.into(),
            ..id.clone()
        };
        assert_eq!(site.only(&other).await, Err(gone()), "{folder}");
    }
    let kind = AsideKind::AgentGit;
    assert_eq!(
        site.only(&AsideId { kind, ..id.clone() }).await,
        Err(gone())
    );
    let repo = "../pay".to_string();
    let other = AsideId { repo, ..id.clone() };
    site.only(&other).await.expect_err("no repo");
    fs::remove_dir_all(&trashed.path).expect("remove");
    assert_eq!(site.only(&id).await, Err(gone()));
}

#[tokio::test]
async fn a_removed_work_folder_comes_back_to_its_place() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    fs::write(trashed.path.join("late.rs"), "late").expect("write");
    let id = site.list().await.entries[0].id.clone();
    assert_eq!(site.folders.branch_aside(&id).await.as_deref(), Ok(BRANCH));

    let back = Beside::new(site.next()).put_back(&id).await;

    let folder = site.folder().await;
    assert_eq!(back, Ok(PutBack::WorkFolder(folder.display().to_string())));
    assert_eq!(
        fs::read_to_string(folder.join("late.rs")).expect("read"),
        "late"
    );
    assert_eq!(site.list().await, AsideList::default());
    // Two windows can have the same list.
    assert_eq!(site.folders.put_back(&id).await, Err(question(GONE)));
}

#[tokio::test]
async fn nothing_is_put_back_over_a_work_folder_or_a_file() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let before = site.list().await;
    let id = &before.entries[0].id;
    let folders = site.git_folders().await;
    let folder = folders.folder_of(BRANCH).path().to_path_buf();
    let why = question(format!(
        "{} is in its place now, so nothing was put back. Move that away first, or take what \
         you need from {}",
        folder.display(),
        trashed.path.display()
    ));

    fs::write(&folder, "mine").expect("write");
    assert_eq!(site.folders.put_back(id).await, Err(why.clone()));
    assert_eq!(fs::read_to_string(&folder).expect("read"), "mine");
    fs::remove_file(&folder).expect("remove");
    folders.adopt(BRANCH).await.expect("a new one");
    fs::write(folder.join("mine.rs"), "mine").expect("write");
    assert_eq!(site.folders.put_back(id).await, Err(why));

    assert!(folder.join("mine.rs").exists());
    assert_eq!(site.list().await, before);
}

impl Site {
    /// Without a yes, or with one that isn't for what is there now.
    async fn asked(&self, id: &AsideId, agreed: Option<&AsideMark>) -> (OnlyAside, AsideMark) {
        let answer = self.folders.delete_aside(id, agreed).await;
        let Ok(AsideDeletion::Asks { only, mark }) = answer else {
            panic!("should ask: {answer:?}");
        };
        (*only, mark)
    }
}

#[tokio::test]
async fn something_goes_for_good_only_after_a_yes_to_what_it_has() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    fs::write(trashed.path.join("late.rs"), "late").expect("write");
    let id = site.list().await.entries[0].id.clone();

    let (only, mark) = site.asked(&id, None).await;
    let files = only.files.expect("files");
    assert_eq!(files.new, one("late.rs".into()));
    fs::write(trashed.path.join("later.rs"), "later").expect("write");
    let (more, now) = site.asked(&id, Some(&mark)).await;
    assert_eq!(more.files.expect("files").new.total, 2);
    let gone = Beside::new(site.next()).delete_aside(&id, Some(&now)).await;

    assert_eq!(gone, Ok(AsideDeletion::Deleted { rest: None }));
    assert!(!trashed.path.exists());
    assert_eq!(site.list().await, AsideList::default());
    let again = site.folders.delete_aside(&id, Some(&now)).await;
    assert_eq!(again, Err(question(GONE)));
}

#[tokio::test]
async fn what_nobody_can_read_is_not_deleted() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let id = site.ids(AsideKind::WorkFolder).await.remove(0);
    let (_, mark) = site.asked(&id, None).await;
    fs::write(trashed.path.join(".git/HEAD"), "no commit").expect("write");

    let answer = site.folders.delete_aside(&id, Some(&mark)).await;

    let failure = answer.expect_err("Git can't read it");
    let end = format!(
        ". So nothing was deleted. Look into {} yourself, and delete it by hand if you don't \
         need it",
        trashed.path.display()
    );
    assert!(failure.why.ends_with(&end) && !failure.again, "{failure:?}");
    assert!(trashed.path.exists());
}

/// Whoever deletes it by hand skips all checks.
#[test]
fn only_what_nobody_can_read_is_to_be_deleted_by_hand() {
    let path = PathBuf::from("/trash/entry");
    let found = Trashed {
        branch: BRANCH.into(),
        since: Timestamp::UNIX_EPOCH,
        path: path.clone(),
    };
    let file = |path: PathBuf| GitError::File {
        path,
        why: "permission denied".into(),
    };
    let by_hand = "So nothing was deleted. Look into /trash/entry yourself, and delete it by hand \
                   if you don't need it";
    let passes = "Nothing was deleted";
    let mounted = "Something else is mounted at /trash/entry/data, so nothing was deleted. \
                   Unmount it, then try again";
    let cases = [
        (GitError::Failed("not a git repository".into()), by_hand),
        (file(path.join("closed")), by_hand),
        (
            GitError::Damaged {
                path: path.join("HEAD"),
                why: "it is empty".into(),
            },
            by_hand,
        ),
        (GitError::AlreadyWorking, passes),
        (GitError::TimedOut, passes),
        (GitError::InUse("index.lock".into()), passes),
        (file("/work/closed".into()), passes),
        (GitError::Mounted(path.join("data")), mounted),
        (GitError::Missing(path.clone()), GONE),
    ];
    for (error, end) in cases {
        let failure = not_deleted(error, &found);
        assert!(failure.why.ends_with(end), "{failure:?}");
        assert_eq!(failure.again, end == passes, "{failure:?}");
    }
}

#[tokio::test]
async fn without_a_connection_nothing_is_deleted() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let id = site.list().await.entries[0].id.clone();
    let (_, mark) = site.asked(&id, None).await;
    fs::rename(site.world.path("shop/pay"), site.world.path("shop/away")).expect("rename");

    let answer = site.folders.delete_aside(&id, Some(&mark)).await;

    let failure = answer.expect_err("nobody answers");
    let end = ". Nothing was deleted, because GitHub has to say first which commits it has";
    assert!(failure.why.ends_with(end), "{failure:?}");
    assert!(failure.again && trashed.path.exists());
}

/// Since the last look at GitHub, somebody can have deleted the branch there.
#[tokio::test]
async fn before_something_is_deleted_the_remote_is_asked_again() {
    let site = Site::new().await;
    site.removed().await;
    let id = site.list().await.entries[0].id.clone();
    let (nothing, mark) = site.asked(&id, None).await;
    assert_eq!(nothing.own.total, 0);
    site.world.git_in("shop/pay", &["branch", "-D", BRANCH]);
    assert_eq!(site.only(&id).await.expect("a look").own.total, 0);

    let (only, _) = site.asked(&id, Some(&mark)).await;

    assert_eq!(only.own.total, 1);
}

#[tokio::test]
async fn nothing_is_deleted_while_a_terminal_is_open_in_it() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let id = site.list().await.entries[0].id.clone();
    let (_, mark) = site.asked(&id, None).await;
    let mut shell = std::process::Command::new("sleep");
    let mut shell = shell
        .arg("60")
        .current_dir(&trashed.path)
        .spawn()
        .expect("a program");

    let answer = site.folders.delete_aside(&id, Some(&mark)).await;

    shell.kill().expect("kill");
    shell.wait().expect("wait");
    let why = question(format!(
        "A terminal or another program is still open in {}. Close it, then try again",
        trashed.path.display()
    ));
    assert_eq!(answer, Err(why));
    assert!(trashed.path.exists());
    let gone = site.folders.delete_aside(&id, Some(&mark)).await;
    assert_eq!(gone, Ok(AsideDeletion::Deleted { rest: None }));
}

/// Loading from the remote can take long.
#[tokio::test]
async fn a_terminal_that_is_opened_while_the_remote_is_asked_is_noticed() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let id = site.list().await.entries[0].id.clone();
    let (_, mark) = site.asked(&id, None).await;
    let folders = site.git_folders().await;
    let all = steps_of(site.folders.delete_aside(&id, None)).await;
    let last = all - steps_of(folders.give_up(&trashed, None)).await - 1;
    let shell = Rc::new(RefCell::new(None));
    let (opened, path, step) = (shell.clone(), trashed.path.clone(), Cell::new(0));
    let open = move || {
        if step.replace(step.get() + 1) == last {
            let mut program = Command::new("sleep");
            let program = program.arg("60").current_dir(&path).spawn();
            *opened.borrow_mut() = Some(Ended(program.expect("a program")));
        }
    };

    let answer = watch(open, site.folders.delete_aside(&id, Some(&mark))).await;

    assert!(shell.borrow().is_some(), "it was opened");
    let failure = answer.expect_err("it is open");
    assert!(
        failure.why.starts_with("A terminal or another program"),
        "{failure:?}"
    );
    assert!(trashed.path.exists());
}

async fn steps_of<T>(work: impl Future<Output = T>) -> usize {
    let steps = Rc::new(Cell::new(0));
    let count = steps.clone();
    watch(move || count.set(count.get() + 1), work).await;
    steps.get()
}

/// The user has deleted the work folder by hand, and nobody has put anything aside.
#[tokio::test]
async fn what_an_agent_has_left_is_in_the_list_until_there_is_a_work_folder() {
    let site = Site::new().await;
    site.make().await;
    let left = site.agent();
    fs::create_dir_all(&left).expect("folder");
    assert_eq!(site.list().await, AsideList::default());
    let (folder, away) = (site.folder().await, site.world.path("away"));

    fs::rename(&folder, &away).expect("rename");

    let list = site.list().await;
    assert_eq!(
        (list.entries.len(), &*list.unread),
        (1, &[][..]),
        "{list:?}"
    );
    let entry = &list.entries[0];
    assert_eq!(entry.id.kind, AsideKind::LeftByAgent);
    assert_eq!((&*entry.branch, entry.stays_until), (BRANCH, None));
    assert_eq!(entry.path, left.display().to_string());
    assert_eq!(
        site.folders.branch_aside(&entry.id).await.as_deref(),
        Ok(BRANCH)
    );
    fs::rename(&away, &folder).expect("rename");
    assert_eq!(site.folders.put_back(&entry.id).await, Err(question(GONE)));
}

/// An editor or a build can have made the folder again.
#[tokio::test]
async fn what_is_no_work_folder_hides_nothing_of_an_agent() {
    let site = Site::new().await;
    site.make().await;
    fs::create_dir_all(site.agent()).expect("folder");
    let (folder, away) = (site.folder().await, site.world.path("away"));
    fs::rename(&folder, &away).expect("rename");
    let why = question(format!(
        "{} is in its place now, so nothing was put back. Move that away first, or take what \
         you need from {}",
        folder.display(),
        site.agent().display()
    ));
    let in_place: [(&str, &dyn Fn()); 3] = [
        ("a file", &|| fs::write(&folder, "mine").expect("write")),
        ("a link", &|| symlink(&away, &folder).expect("link")),
        ("empty", &|| fs::create_dir(&folder).expect("folder")),
    ];
    for (what, put) in in_place {
        put();

        let ids = site.ids(AsideKind::LeftByAgent).await;

        assert_eq!(ids.len(), 1, "{what}");
        let back = site.folders.put_back(&ids[0]).await;
        assert_eq!(back, Err(why.clone()), "{what}");
        let deletion = site.folders.delete_aside(&ids[0], None).await;
        let failure = deletion.expect_err("Git can't read an empty folder");
        assert!(failure.why.contains("by hand"), "{what}: {failure:?}");
        fs::remove_file(&folder)
            .or_else(|_| fs::remove_dir(&folder))
            .expect("remove");
    }
    assert!(site.agent().exists());
}

#[tokio::test]
async fn what_git_can_not_read_of_an_agent_stays_and_the_answer_says_so() {
    let site = Site::new().await;
    site.make().await;
    fs::create_dir_all(site.agent()).expect("folder");
    fs::remove_dir_all(site.folder().await).expect("delete");
    let before = site.list().await;

    let back = site.folders.put_back(&before.entries[0].id).await;

    let Err(failure) = back else {
        panic!("there is nothing to put back: {back:?}");
    };
    let start = format!("Git can't read all of {} (", site.agent().display());
    let end = "), so nothing was put back. It stays there. Take what you need from there, or \
               repair it and try again";
    let is_right = failure.why.starts_with(&start) && failure.why.ends_with(end);
    assert!(is_right && !failure.again, "{failure:?}");
    assert_eq!(site.list().await, before);
}

impl Site {
    /// Where the present Git folder of the agent is.
    fn agent(&self) -> PathBuf {
        let agents = self.world.path("works/agents/shop/pay");
        agents.join(folder_name())
    }

    async fn ids(&self, kind: AsideKind) -> Vec<AsideId> {
        let entries = self.list().await.entries;
        let ids = entries.into_iter().map(|entry| entry.id);
        ids.filter(|id| id.kind == kind).collect()
    }
}

/// The Git folder of the agent goes to the trash inside of the work folder.
#[tokio::test]
async fn both_kinds_of_one_branch_come_back_and_nothing_stays_hidden() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    let inside = trashed.path.join(".git/agent.git");
    fs::create_dir_all(&inside).expect("folder");
    fs::write(inside.join("newer"), "").expect("write");
    let old = site.old_agent("shop/pay", &format!("{SINCE}~{}", folder_name()));
    fs::write(old.join("older"), "").expect("write");
    fs::create_dir_all(site.agent()).expect("folder");
    fs::write(site.agent().join("newest"), "").expect("write");
    let work = site.ids(AsideKind::WorkFolder).await.remove(0);
    let agent = site.ids(AsideKind::AgentGit).await.remove(0);

    site.folders.put_back(&work).await.expect("back");
    assert!(
        site.agent().join("newer").exists(),
        "it came with the folder"
    );
    // As after a stop right before that.
    let hidden = site.folder().await.join(".git/agent.git");
    fs::rename(site.agent(), &hidden).expect("rename");
    site.folders.put_back(&agent).await.expect("back");

    assert!(site.agent().join("older").exists());
    assert!(!hidden.exists());
    let list = site.list().await;
    let has = |name: &str| {
        let paths = list.entries.iter().map(|entry| Path::new(&entry.path));
        paths.filter(|path| path.join(name).exists()).count()
    };
    assert_eq!((has("newer"), has("newest"), list.entries.len()), (1, 1, 2));
}

/// In its place, it would block the branch.
#[tokio::test]
async fn what_somebody_has_changed_by_hand_is_not_put_back() {
    let damage = |what: &str, path: &Path, elsewhere: &Path| {
        match what {
            "no Git folder" => return fs::remove_dir_all(path.join(".git")).expect("remove"),
            _ => fs::rename(path, elsewhere).expect("rename"),
        }
        match what {
            "a file" => fs::write(path, "mine").expect("write"),
            "empty" => fs::create_dir(path).expect("folder"),
            _ => symlink(elsewhere, path).expect("link"),
        }
    };
    let site = Site::new().await;
    let trashed = site.removed().await;
    let old = site.old_agent("shop/pay", &format!("{SINCE}~{}", folder_name()));
    let (whole, elsewhere) = (site.world.path("whole"), site.world.path("elsewhere"));
    for (kind, path, what) in [
        (AsideKind::WorkFolder, &trashed.path, "a file"),
        (AsideKind::WorkFolder, &trashed.path, "empty"),
        (AsideKind::WorkFolder, &trashed.path, "a link"),
        (AsideKind::WorkFolder, &trashed.path, "no Git folder"),
        (AsideKind::AgentGit, &old, "a file"),
        (AsideKind::AgentGit, &old, "a link"),
    ] {
        let id = site.ids(kind).await.remove(0);
        damage(what, path, &elsewhere);
        if kind == AsideKind::AgentGit {
            site.git_folders().await.adopt(BRANCH).await.ok();
        }

        let back = site.folders.put_back(&id).await;

        let why = format!(
            "Somebody has changed {} by hand, so it can't be put back. Take what you need from \
             there",
            path.display()
        );
        assert_eq!(back, Err(question(why)), "{what}");
        assert!(path.symlink_metadata().is_ok(), "{what}");
        assert_eq!(site.ids(kind).await, [id], "{what}");
        if what != "no Git folder" {
            fs::rename(path, &whole).expect("rename");
            fs::remove_file(&whole)
                .or_else(|_| fs::remove_dir(&whole))
                .expect("remove");
            fs::rename(&elsewhere, path).expect("rename");
        }
    }
}

#[tokio::test]
async fn an_agent_gets_nothing_back_while_something_else_is_in_the_place_of_the_work_folder() {
    let site = Site::new().await;
    site.make().await;
    let old = site.old_agent("shop/pay", &format!("{SINCE}~{}", folder_name()));
    let folder = site.folder().await;
    fs::remove_dir_all(&folder).expect("delete");
    fs::write(&folder, "mine").expect("write");
    let id = site.ids(AsideKind::AgentGit).await.remove(0);

    let back = site.folders.put_back(&id).await;

    let why = format!(
        "{} is in its place now, so nothing was put back. Move that away first, or take what \
         you need from {}",
        folder.display(),
        old.display()
    );
    assert_eq!(back, Err(question(why)));
    assert!(old.exists());
}

/// The next agent would begin without it, and nobody has said so.
#[tokio::test]
async fn an_agent_keeps_its_git_folder_if_nothing_can_be_put_back() {
    let site = Site::new().await;
    site.removed().await;
    fs::create_dir_all(site.agent()).expect("folder");
    fs::write(site.agent().join("now"), "").expect("write");
    let before = site.list().await;
    let works = site.world.path("works/work/shop/pay");
    fs::remove_dir_all(&works).expect("delete");
    fs::write(&works, "no folder").expect("write");

    let id = site.ids(AsideKind::WorkFolder).await.remove(0);
    let back = site.folders.put_back(&id).await;

    assert!(back.is_err(), "{back:?}");
    assert!(site.agent().join("now").exists());
    assert_eq!(site.list().await, before);
}

/// Neither a new work folder nor a word that something came back.
#[tokio::test]
async fn an_agent_without_commits_gets_no_new_work_folder() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let folders = site.git_folders().await;
    let folder = folders.folder_of(BRANCH);
    folders.prepare_agent(&folder).await.expect("an agent");
    folders.put_agent_aside(BRANCH).await.expect("aside");
    fs::remove_dir_all(folder.path()).expect("delete");
    let before = site.list().await;

    let back = site.folders.put_back(&before.entries[0].id).await;

    let why = format!(
        "The agent has no commits there that GitHub lacks, so nothing was put back. If it has \
         staged files or other repos, they are in {}",
        before.entries[0].path
    );
    assert_eq!(back, Err(question(why)));
    assert!(!folder.path().exists());
    assert_eq!(site.list().await, before);
}

/// The name of a folder for this branch, as Git's part of cruisectl writes it.
fn folder_name() -> String {
    BRANCH.replace('/', "~")
}

#[tokio::test]
async fn an_agent_gets_its_git_folder_back_and_the_later_one_joins_the_list() {
    let site = Site::new().await;
    site.make().await;
    let old = site.old_agent("shop/pay", &format!("{SINCE}~{}", folder_name()));
    fs::write(old.join("first"), "").expect("write");
    let now = site.world.path("works/agents/shop/pay").join(folder_name());
    fs::create_dir_all(&now).expect("folder");
    fs::write(now.join("second"), "").expect("write");
    let id = site.list().await.entries[0].id.clone();

    let back = site.folders.put_back(&id).await;

    let folder = site.folder().await.display().to_string();
    assert_eq!(back, Ok(PutBack::AgentGit(folder)));
    assert!(now.join("first").exists());
    let list = site.list().await;
    assert_eq!(list.entries.len(), 1, "{list:?}");
    assert_ne!(list.entries[0].id, id);
    assert!(Path::new(&list.entries[0].path).join("second").exists());
}

#[tokio::test]
async fn nothing_is_put_back_or_deleted_while_a_program_still_runs_there() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let old = site.old_agent("shop/pay", &format!("{SINCE}~{}", folder_name()));
    let id = site.list().await.entries[0].id.clone();
    let folder = site.folder().await;
    let program = in_sandbox(&folder);

    let failure = site.folders.put_back(&id).await.expect_err("it runs");
    let deleted = site.folders.delete_aside(&id, None).await;

    drop(program);
    assert_eq!(deleted, Err(failure.clone()));
    let why = "A program from earlier still runs in the work folder";
    assert!(failure.why.starts_with(why) && failure.again, "{failure:?}");
    assert!(old.exists());
}

/// The user has deleted the work folder by hand.
#[tokio::test]
async fn commits_of_an_agent_without_a_work_folder_come_into_a_new_one() {
    into_a_new_folder(AsideKind::AgentGit).await;
}

#[tokio::test]
async fn commits_that_an_agent_has_left_come_into_a_new_work_folder() {
    into_a_new_folder(AsideKind::LeftByAgent).await;
}

/// An empty folder is in the place of the work folder, as an editor makes it again.
#[tokio::test]
async fn what_an_agent_has_left_goes_after_a_yes() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let folders = site.git_folders().await;
    let folder = folders.folder_of(BRANCH);
    let agent = folders.prepare_agent(&folder).await.expect("an agent");
    let commit = site.world.agent_work(&agent, "late.rs");
    fs::remove_dir_all(folder.path()).expect("delete");
    fs::create_dir(folder.path()).expect("folder");
    let id = site.ids(AsideKind::LeftByAgent).await.remove(0);

    let (only, mark) = site.asked(&id, None).await;
    assert_eq!(only.agent.first[0].id, Sha(commit.to_string()));
    let gone = site.folders.delete_aside(&id, Some(&mark)).await;

    assert_eq!(gone, Ok(AsideDeletion::Deleted { rest: None }));
    assert!(!site.agent().exists());
    assert_eq!(site.list().await, AsideList::default());
}

async fn into_a_new_folder(kind: AsideKind) {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    let folders = site.git_folders().await;
    let folder = folders.folder_of(BRANCH);
    let agent = folders.prepare_agent(&folder).await.expect("an agent");
    let commit = site.world.agent_work(&agent, "late.rs");
    fs::remove_dir_all(folder.path()).expect("delete");
    if kind == AsideKind::AgentGit {
        folders.put_agent_aside(BRANCH).await.expect("aside");
    }
    let newest = site.main_moves("main.rs", "main");
    let id = site.list().await.entries[0].id.clone();
    assert_eq!(id.kind, kind);

    let back = site.folders.put_back(&id).await;

    let Ok(PutBack::NewFolder(rescued)) = back else {
        panic!("a new folder: {back:?}");
    };
    assert_eq!(rescued.path, folder.path().display().to_string());
    assert_eq!(rescued.commits.total, 1);
    assert_eq!(rescued.commits.first[0].id, Sha(commit.to_string()));
    let name = format!("refs/agent/kept/{commit}");
    assert_eq!(site.world.commit_of(folder.path(), &name), commit);
    let head = site.world.commit_of(folder.path(), "HEAD");
    assert_eq!(Sha(head.to_string()), newest);
    let kinds: Vec<_> = site.list().await.entries;
    let kinds: Vec<_> = kinds.iter().map(|entry| entry.id.kind).collect();
    assert_eq!(kinds, [AsideKind::AgentGit], "the rest is only there");
}

#[tokio::test]
async fn what_stays_behind_of_an_agent_is_named() {
    let site = Site::new().await;
    site.make().await;
    let folder = site.git_folders().await.folder_of(BRANCH);
    let path = folder.path().display().to_string();
    let id = Commit::parse(&"c".repeat(40)).expect("an id");

    let shown = rescued_work(&Rescued {
        created: Created {
            folder,
            has_filters: false,
            submodules: Vec::new(),
        },
        commits: Vec::new(),
        staged: vec![StagedFile {
            id,
            path: "sta\u{202e}ged".into(),
        }],
        repos: vec!["modules/lib".into()],
    });

    let none = FirstOf {
        first: Vec::new(),
        total: 0,
    };
    let expected = RescuedWork {
        path,
        commits: none,
        staged: one("staged".into()),
        repos: one("modules/lib".into()),
    };
    assert_eq!(shown, expected);
}
