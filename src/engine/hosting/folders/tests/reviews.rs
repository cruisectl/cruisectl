//! What a reviewer gets to see of a work.

use super::*;
use crate::domain::weakened::Text;
use crate::engine::works::review::{changed_since, not_changed_any_more};

const NEW: &str = "pub fn new() {}\n";

/// A work with one commit.
async fn committed(site: &Site) -> Sha {
    let base = site.make().await;
    site.write("new.rs", NEW).await;
    site.commit(&base).await
}

#[tokio::test]
async fn a_reviewer_reads_exactly_the_commit() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let commit = committed(&site).await;
    site.write("new.rs", "of a later try\n").await;
    site.write("later.rs", "in no commit\n").await;

    let copy = site.folders.review_place(&place(), &commit).await;
    let copy = copy.expect("a place");

    let read = |name: &str| fs::read_to_string(copy.folder.join(name)).ok();
    assert_eq!(read("new.rs").as_deref(), Some(NEW));
    assert_eq!(read("later.rs"), None);
    assert_ne!(copy.folder, site.folder().await);
    assert!(copy.is_copy);
    let own = site.folders.agent_place(&place()).await.expect("a place");
    assert!(!own.is_copy);
    site.folders.leave_place(&own).await;

    // What is written there reaches nobody, and is gone after the step.
    fs::write(copy.folder.join("new.rs"), "changed\n").expect("write");
    site.folders.leave_place(&copy).await;
    assert_eq!(site.temps(), 0);
    assert_eq!(site.read("new.rs").await, "of a later try\n");
    assert_eq!(site.read("later.rs").await, "in no commit\n");
}

/// It can be of another service than the one that builds, and nobody has agreed to that.
#[tokio::test]
async fn the_second_agent_gets_all_changes_but_no_copy_of_an_ignored_file() {
    let more = "setup = \"echo made > made.log\"\ncopy_files = [\".env.test\"]";
    let site = Site::with(more).await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.main_moves(".gitignore", "*.log\n.env*\n");
    site.world.write("repo/.env.test", "of the user\n");
    site.make().await;
    let folder = site.folder().await;
    let stop = CancellationToken::new();
    let prepared = FolderHands::prepare(&site.folders, &place(), &[".env.test".into()], stop).await;
    assert!(matches!(prepared.expect("ready").how, Ok(Cut::Done(_))));
    assert_eq!(site.read(".env.test").await, "of the user\n");
    site.write("new.rs", "in no commit\n").await;

    let copy = site.folders.reading_place(&place()).await.expect("a place");

    let read = |name: &str| fs::read_to_string(copy.folder.join(name)).ok();
    assert_eq!(read("new.rs").as_deref(), Some("in no commit\n"));
    assert_eq!((read(".env.test"), read("made.log")), (None, None));
    assert_ne!(copy.folder, folder);
    assert!(!copy.reads.iter().any(|path| path.starts_with(&folder)));
    site.folders.leave_place(&copy).await;
    assert_eq!(site.temps(), 0);

    // Under another name, it would be one that Git doesn't ignore.
    let long = "of the user, and long enough to count\n";
    fs::write(folder.join(".env.test"), long).expect("write");
    fs::write(folder.join("moved.txt"), long).expect("write");
    let refused = site.folders.reading_place(&place()).await;
    let why = refused.expect_err("a copy").why;
    assert!(why.contains("moved.txt"), "{why}");
    assert_eq!(site.temps(), 0, "nothing is left");
}

#[tokio::test]
async fn the_folder_of_the_work_stays_when_its_agent_is_done() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    committed(&site).await;
    let agent = site.folders.agent_place(&place()).await.expect("a place");

    site.folders.leave_place(&agent).await;

    assert_eq!(site.temps(), 0);
    assert!(agent.git.exists());
    assert_eq!(site.read("new.rs").await, NEW);
}

#[tokio::test]
async fn without_the_commit_nobody_reviews() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    committed(&site).await;
    let gone = Sha("5".repeat(40));

    let copy = site.folders.review_place(&place(), &gone).await;

    let failure = copy.expect_err("there is no such commit");
    assert!(!failure.again, "{failure:?}");
    assert_eq!(site.temps(), 0, "nothing is left");
    assert!(site.folders.changed(&place(), &gone).await.is_err());
}

#[tokio::test]
async fn only_what_the_work_has_changed_is_reviewed() {
    let site = Site::new().await;
    let commit = committed(&site).await;
    let tree = site.folders.tree(&place()).await.expect("a tree");
    site.write("later.rs", "in no commit\n").await;
    site.main_moves("other.rs", "of somebody else\n");
    site.folders.remote(&place()).await.expect("a look");

    let changed = site.folders.changed(&place(), &commit).await;

    let changed = changed.expect("the changes");
    assert_eq!(changed.tree, tree);
    let [file] = &changed.files[..] else {
        panic!("{:?}", changed.files);
    };
    assert_eq!(file.path, "new.rs");
    assert_eq!(
        (&file.was, &file.now),
        (&None, &Some(Text::Whole(NEW.into())))
    );
}

/// Git calls a copy a new file, and a renamed one as soon as the other is gone.
#[tokio::test]
async fn a_file_that_a_repair_deletes_is_among_the_repairs() {
    let site = Site::new().await;
    let text = "fn pay() {}\nfn refund() {}\nfn cancel() {}\n";
    site.main_moves("old.rs", text);
    let base = site.make().await;
    site.write("copy.rs", text).await;
    let first = site.commit(&base).await;
    fs::remove_file(site.folder().await.join("old.rs")).expect("remove");
    let second = site.commit(&first).await;
    let changes = async |commit: &Sha| {
        let changed = site.folders.changed(&place(), commit).await;
        changed.expect("the changes").files
    };
    let (before, now) = (changes(&first).await, changes(&second).await);
    let [renamed] = &now[..] else {
        panic!("{now:?}");
    };
    assert_eq!(renamed.old_path.as_deref(), Some("old.rs"));

    assert_eq!(not_changed_any_more(&before, &now), [""; 0]);
    let repairs = changed_since(&before, &now, Vec::new());

    let [deleted] = &repairs[..] else {
        panic!("{repairs:?}");
    };
    assert_eq!(deleted.path, "old.rs");
    assert_eq!(
        (&deleted.was, &deleted.now),
        (&Some(Text::Whole(text.into())), &None)
    );
}
