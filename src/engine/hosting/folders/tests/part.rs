//! The folder for one of several pull requests that a finished change becomes.

use super::prepare::{ENV, known};
use super::*;
use crate::engine::works::PartStart;

fn part() -> WorkPlace {
    WorkPlace {
        id: WorkId(Uuid::from_u128(8)),
        branch: format!("{BRANCH}-part-1"),
        ..place()
    }
}

fn names(files: &[&str]) -> Vec<String> {
    files.iter().map(ToString::to_string).collect()
}

/// Two files are changed and pushed, and then somebody else changes one of them.
async fn finished(site: &Site) -> Sha {
    let base = site.make().await;
    site.write("total.rs", "ours\n").await;
    site.write("tax.rs", "tax\n").await;
    let whole = site.commit(&base).await;
    let pushed = site.folders.push(&place(), &whole).await;
    pushed.expect("push");
    whole
}

async fn make(site: &Site, whole: &Sha, files: &[&str]) -> Result<PartStart, Failure> {
    let files = names(files);
    site.folders.make_part(&part(), whole, &files).await
}

async fn find(site: &Site, whole: &Sha, files: &[&str]) -> Result<Option<PartStart>, Failure> {
    let files = names(files);
    site.folders.find_part(&part(), whole, &files).await
}

async fn read(site: &Site, file: &str) -> Option<String> {
    let folder = site.folder_of(&part().branch).await;
    fs::read_to_string(folder.join(file)).ok()
}

#[tokio::test]
async fn a_part_begins_with_the_newest_main_and_its_own_files() {
    let site = Site::new().await;
    let whole = finished(&site).await;
    let main = site.main_moves("other.rs", "other\n");

    let made = make(&site, &whole, &["tax.rs"]).await.expect("a part");

    assert_eq!(made.start.base, main);
    assert_eq!((made.conflicts.len(), made.missing.len()), (0, 0));
    assert_eq!(read(&site, "other.rs").await.as_deref(), Some("other\n"));
    assert_eq!(read(&site, "tax.rs").await.as_deref(), Some("tax\n"));
    assert_ne!(read(&site, "total.rs").await.as_deref(), Some("ours\n"));
    // What it has of the change waits for a commit.
    let now = site.folders.tree(&part()).await.expect("files");
    assert_ne!(now, made.start.tree);
    assert_eq!(site.read("total.rs").await, "ours\n", "the whole one stays");
    assert_eq!(find(&site, &whole, &["total.rs"]).await, Ok(None));
    assert_eq!(find(&site, &whole, &["tax.rs"]).await, Ok(Some(made)));
}

#[tokio::test]
async fn a_file_that_main_has_changed_too_is_named() {
    let site = Site::new().await;
    let whole = finished(&site).await;
    site.main_moves("total.rs", "theirs\n");
    let made = make(&site, &whole, &["total.rs"]).await.expect("a part");
    assert_eq!(made.conflicts, names(&["total.rs"]));
}

/// It could move the cursor of the terminal, for example.
#[tokio::test]
async fn the_name_of_a_file_is_safe_to_show() {
    let site = Site::new().await;
    let base = site.make().await;
    let name = "to\u{1b}[2Jtal.rs";
    site.write(name, "ours\n").await;
    let whole = site.commit(&base).await;
    let pushed = site.folders.push(&place(), &whole).await;
    pushed.expect("push");
    site.main_moves(name, "theirs\n");
    let made = make(&site, &whole, &[name]).await.expect("a part");
    assert_eq!(made.conflicts, [clean(name)]);
    assert_ne!(made.conflicts, names(&[name]));
}

#[tokio::test]
async fn a_file_that_is_not_in_the_change_is_a_question() {
    let site = Site::new().await;
    let whole = finished(&site).await;
    let failure = make(&site, &whole, &["tax.rs", "nowhere.rs"]).await;
    let failure = failure.expect_err("a question");
    assert!(!failure.again, "{failure:?}");
    assert!(failure.why.contains("nowhere.rs"), "{failure:?}");
    assert_eq!(site.folders.path(&part()).await, Ok(None));
    assert_eq!(find(&site, &whole, &["tax.rs"]).await, Ok(None));
}

/// The user can say something about it before an agent has worked.
#[tokio::test]
async fn a_file_that_would_stop_a_commit_is_named() {
    let site = Site::new().await;
    site.make().await;
    let large = "x\n".repeat(3 * 1024 * 1024);
    site.write("large.txt", &large).await;
    site.write("tax.rs", "tax\n").await;
    // By hand, since a commit of ours would stop here too.
    let folder = site.folder().await;
    let git = |words: &[&str]| site.world.git_in(&folder, words);
    git(&["add", "--all"]);
    git(&["commit", "--quiet", "-m", "whole"]);
    git(&["push", "--quiet", "origin", "HEAD"]);
    let whole = Sha(git(&["rev-parse", "HEAD"]));
    let made = make(&site, &whole, &["large.txt", "tax.rs"]).await;
    assert_eq!(made.expect("a part").held_up, names(&["large.txt"]));
}

/// It can be all that somebody has of their work on it.
#[tokio::test]
async fn an_earlier_folder_of_a_part_stays() {
    let site = Site::new().await;
    let whole = finished(&site).await;
    make(&site, &whole, &["tax.rs"]).await.expect("a part");
    let folder = site.folder_of(&part().branch).await;
    fs::write(folder.join("tax.rs"), "mine\n").expect("write");
    assert_eq!(find(&site, &whole, &["tax.rs"]).await, Ok(None));

    let failure = make(&site, &whole, &["total.rs"]).await;

    let failure = failure.expect_err("a question");
    assert!(!failure.again, "{failure:?}");
    assert_eq!(read(&site, "tax.rs").await.as_deref(), Some("mine\n"));
}

/// Such as one that the user has made and never used.
#[tokio::test]
async fn an_empty_folder_from_earlier_makes_room_for_a_part() {
    let site = Site::new().await;
    let whole = finished(&site).await;
    site.folders.make(&part()).await.expect("a folder");
    assert_eq!(find(&site, &whole, &["tax.rs"]).await, Ok(None));
    make(&site, &whole, &["tax.rs"]).await.expect("a part");
    assert_eq!(read(&site, "tax.rs").await.as_deref(), Some("tax\n"));
}

/// The user has dropped the work on this part, and splits the change again.
#[tokio::test]
async fn an_earlier_folder_with_only_a_setup_makes_room_for_a_part() {
    let more = "setup = \"mkdir -p deps && touch deps/made\"\ncopy_files = [\".env.test\"]";
    let Some(site) = prepare::site(more).await else {
        return;
    };
    let whole = finished(&site).await;
    site.folders.make(&part()).await.expect("a folder");
    let stop = CancellationToken::new();
    let readied = FolderHands::prepare(&site.folders, &part(), &known(), stop).await;
    let how = readied.expect("a folder").how;
    assert!(matches!(how, Ok(Cut::Done(_))), "{how:?}");
    let folder = site.folder_of(&part().branch).await;
    assert!(folder.join("deps/made").exists() && folder.join(ENV).exists());

    make(&site, &whole, &["tax.rs"]).await.expect("a part");

    assert_eq!(read(&site, "tax.rs").await.as_deref(), Some("tax\n"));
    assert!(!folder.join("deps").exists() && !folder.join(ENV).exists());
}

/// The user has dropped the part before they could read what a setup had undone there.
#[tokio::test]
async fn a_part_that_begins_again_still_tells_of_lost_changes() {
    let site = Site::new().await;
    let whole = finished(&site).await;
    site.folders.make(&part()).await.expect("a folder");
    let (folders, folder) = site.folders.open(&part()).await.expect("open");
    let note = r#"{"version":1,"done":null,"begun":null,"changed":{},"lost":["total.rs"]}"#;
    let file = folder.path().join(".git/cruisectl-setup.json");
    fs::write(file, note).expect("a note");
    let lost = folders.lost_by_setup(&folder).await;
    assert_eq!(lost, Ok(vec![PathBuf::from("total.rs")]));
    let main = site.main_moves("other.rs", "other\n");

    let again = make(&site, &whole, &["tax.rs"]).await.expect("a new one");

    assert_eq!(again.start.base, main);
    let (folders, folder) = site.folders.open(&part()).await.expect("open");
    assert_eq!(folders.lost_by_setup(&folder).await, lost);
}
