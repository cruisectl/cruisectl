//! The files of a commit, as nobody can change them any more.

use std::os::unix::fs::symlink;
use std::path::Path;

use super::story::Story;
use crate::git::{FileKind, FileSide, GitError, Text};

fn find<'a>(files: &'a [FileSide], path: &str) -> &'a FileSide {
    let mut files = files.iter();
    files.find(|file| file.path == Path::new(path)).expect(path)
}

fn text(text: &str) -> Text {
    Text::Whole(text.into())
}

#[tokio::test]
async fn files_are_read_as_the_commit_has_them() {
    let story = Story::new().await;
    story.write("deep/größe\n.rs", "ours\n");
    symlink("total.rs", story.path("link")).expect("link");
    story.write("binary", b"a\0b");
    story.write("large.txt", "x".repeat(1024 * 1024 + 1));
    let head = story.commit(&story.start).await;
    // Neither of these is in the commit.
    story.write("deep/größe\n.rs", "later\n");
    story.write("later.rs", "later\n");
    let folders = &story.world.folders;

    let files = folders.files_at(&story.folder, &head).await.expect("files");
    assert!(files.iter().all(|file| file.text == Text::NotRead));
    let files = folders.with_texts(&story.folder, files).await;
    let files = files.expect("texts");

    assert_eq!(find(&files, "deep/größe\n.rs").text, text("ours\n"));
    // From before the story.
    assert_eq!(find(&files, "src/tax.rs").text, text("two\n"));
    let link = find(&files, "link");
    assert_eq!((link.kind, &link.text), (FileKind::Link, &text("total.rs")));
    assert_eq!(find(&files, "binary").text, Text::NotText);
    assert_eq!(find(&files, "large.txt").text, Text::NotRead);
    assert!(files.iter().all(|file| file.path != Path::new("later.rs")));
}

#[tokio::test]
async fn a_commit_that_is_not_there_has_no_files() {
    let story = Story::new().await;
    let nowhere = crate::git::Commit::parse(&"1".repeat(40)).expect("a commit");
    let files = story.world.folders.files_at(&story.folder, &nowhere).await;
    assert!(matches!(files, Err(GitError::NoCommit(_))));
}

#[tokio::test]
async fn the_history_says_which_commit_came_first() {
    let story = Story::new().await;
    story.write("src/pay.rs", "ours\n");
    let head = story.commit(&story.start).await;
    let nowhere = crate::git::Commit::parse(&"1".repeat(40)).expect("a commit");
    let folders = &story.world.folders;
    let is_before = async |old, new| folders.is_before(&story.folder, old, new).await;

    assert!(is_before(&story.start, &head).await.expect("an answer"));
    for (old, new) in [(&head, &story.start), (&head, &head), (&nowhere, &head)] {
        assert!(!is_before(old, new).await.expect("an answer"));
    }
    let lost = is_before(&head, &nowhere).await;
    assert!(matches!(lost, Err(GitError::NoCommit(_))));
}
