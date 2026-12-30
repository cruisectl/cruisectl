//! What a repo tells everybody who works in it, before anybody does.

use super::*;
use crate::engine::hosting::folders::RepoGuides;

#[tokio::test]
async fn the_guide_of_a_repo_is_the_one_that_its_remote_has_now() {
    let site = Site::new().await;
    let guide = site.folders.guide_of("Shop/Pay").await.expect("a guide");
    assert_eq!((guide.files, guide.left_out), (vec![], vec![]));

    site.main_moves("AGENTS.md", "- Read no clock.\n");
    site.main_moves("GEMINI.md", "@AGENTS.md\n");
    site.main_moves("CLAUDE.md", &"long ".repeat(300_000));
    site.main_moves("README.md", "For people.\n");
    // Nobody else has this yet.
    site.world.write("repo/AGENTS.md", "- Of one person.\n");

    let guide = site.folders.guide_of("shop/pay").await.expect("a guide");

    let files = [
        ("GEMINI.md", "@AGENTS.md\n"),
        ("AGENTS.md", "- Read no clock.\n"),
    ];
    assert_eq!(
        guide.files,
        files.map(|(name, text)| (name.into(), text.into()))
    );
    assert_eq!(guide.left_out, ["CLAUDE.md, since it has more than 1 MB"]);
}

#[tokio::test]
async fn a_repo_that_the_settings_do_not_know_has_no_guide_to_read() {
    let site = Site::new().await;
    let unread = site.folders.guide_of("shop/other").await;
    let why = unread.expect_err("not there").why;
    assert!(why.contains("shop/other"), "{why}");
}
