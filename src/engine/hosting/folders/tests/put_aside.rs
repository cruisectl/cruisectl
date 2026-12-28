//! The list of what was put aside, and a look into one of them.

use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::domain::put_aside::{AsideEntry, AsideId, AsideKind, AsideList, OnlyAside};
use crate::engine::hosting::AsideFolders;
use crate::engine::hosting::folders::put_aside::NOT_LINKED;
use crate::git::Trashed;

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
async fn an_old_git_folder_of_an_agent_is_in_the_list_and_stays_for_good() {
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
    assert_eq!(list.entries[0].stays_until, None);
}

/// Only the user's settings are gone, not the work.
#[tokio::test]
async fn a_repo_that_is_no_longer_in_the_settings_is_named() {
    let site = Site::new().await;
    let trashed = site.removed().await;
    site.write_settings(String::new());

    let list = site.list().await;

    assert_eq!(list.entries, []);
    let place = trashed
        .path
        .parent()
        .expect("a folder")
        .display()
        .to_string();
    let why =
        "Your settings have no repo shop/pay any more, or its folder is missing. Bring it back.";
    assert_eq!(unread(&list), [(&*place, why)]);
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
    for name in ["works/trash", "works/git/old"] {
        fs::write(site.world.path(name), "").expect("write");
    }

    let list = site.list().await;

    let whys: Vec<_> = unread(&list).into_iter().map(|(_, why)| why).collect();
    assert_eq!(whys, ["Could not open it: not a directory."; 2]);
}

/// The Git data of a repo can be lost while its work folders are still there.
#[tokio::test]
async fn work_folders_of_a_repo_that_is_not_linked_are_named() {
    let site = Site::new().await;
    let place = site.world.path("works/trash/shop/pay");
    fs::create_dir_all(place.join(format!("{SINCE}~plain"))).expect("folder");

    let list = site.list().await;

    assert_eq!(list.entries, []);
    let place = place.display().to_string();
    assert_eq!(unread(&list), [(&*place, NOT_LINKED)]);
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
    let gone = || question("It isn't there any more, so look at the list again");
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
