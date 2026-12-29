//! The files that a review names, as the commit has them.

use super::*;
use crate::domain::proof::{Answer, CriterionId, HeadTest, Proposal, Target};
use crate::domain::weakened::Text;

const PAY: &str = "#[test]\nfn takes_visa() { assert!(pay()); }\n";

fn proposal(commit: &Sha, path: &str) -> Proposal {
    Proposal {
        criterion: CriterionId::of("Visa works"),
        commit: commit.clone(),
        answer: Answer::Met,
        target: Some(Target::Test {
            path: path.into(),
            name: "takes_visa".into(),
        }),
        dispute: None,
    }
}

fn found(path: &str) -> HeadTest {
    HeadTest {
        path: path.into(),
        name: "takes_visa".into(),
        line: 2,
        is_skipped: false,
    }
}

#[tokio::test]
async fn a_test_is_looked_up_in_the_commit() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("src/pay.rs", PAY).await;
    let commit = site.commit(&base).await;
    // Later changes in the folder count for nothing.
    site.write("src/pay.rs", "").await;

    let look = async |commit: &Sha| {
        let proposals = [proposal(commit, "src/pay.rs")];
        let tests = site.folders.tests_at(&place(), commit, &proposals).await;
        tests.expect("a look")
    };

    let tests = look(&commit).await;
    assert_eq!(
        (&tests.commit, &tests.found[..]),
        (&commit, &[found("src/pay.rs")][..])
    );
    assert_eq!(tests.unread, []);
    assert_eq!(look(&base).await.found, []);
    let gone = Sha("5".repeat(40));
    let tests = site.folders.tests_at(&place(), &gone, &[]).await;
    assert!(tests.is_err(), "nobody could look");
}

#[tokio::test]
async fn a_link_stands_for_the_file_that_it_leads_to() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("shared/pay.txt", PAY).await;
    site.write("tests/readme", "").await;
    let folder = site.folder().await;
    for (to, name) in [
        ("../shared/pay.txt", "tests/pay.rs"),
        ("../../../etc/passwd", "tests/out.rs"),
        ("pay.rs", "tests/chain.rs"),
        // Neither is the file with this name in the repo.
        ("/readme", "tests/absolute.rs"),
        ("../../tests/readme", "tests/above.rs"),
    ] {
        symlink(to, folder.join(name)).expect("link");
    }
    let commit = site.commit(&base).await;

    let proposals = [proposal(&commit, "tests/pay.rs")];
    let tests = site.folders.tests_at(&place(), &commit, &proposals).await;

    let tests = tests.expect("a look");
    assert_eq!(tests.found, [found("tests/pay.rs")]);
    // Each could have the same test, for all that anybody knows.
    let unread: Vec<_> = tests.unread.iter().map(|one| one.path.as_str()).collect();
    let names = ["above", "absolute", "chain", "out"];
    assert_eq!(unread, names.map(|name| format!("tests/{name}.rs")));

    let text = async |path: &str| {
        let text = site.folders.text_at(&place(), &commit, path).await;
        text.expect("a look")
    };
    assert_eq!(text("tests/pay.rs").await, Some(Text::Whole(PAY.into())));
    assert!(matches!(
        text("tests/out.rs").await,
        Some(Text::TooLarge(_))
    ));
    assert_eq!(text("tests/none.rs").await, None);
    assert_eq!(text("../remote").await, None);
}

/// Its tests may run with the others, and one can have the same name.
#[tokio::test]
async fn a_submodule_may_have_the_same_test() {
    let site = Site::new().await;
    fs::create_dir_all(site.world.path("repo/libs/tax")).expect("folder");
    let commit = site.world.commit_of("repo", "HEAD");
    let link = format!("160000,{commit},libs/tax");
    site.world
        .git_in("repo", &["update-index", "--add", "--cacheinfo", &link]);
    site.main_moves("src/pay.rs", PAY);
    let base = site.make().await;

    let proposals = [proposal(&base, "src/pay.rs")];
    let tests = site.folders.tests_at(&place(), &base, &proposals).await;

    let tests = tests.expect("a look");
    assert_eq!(tests.found, [found("src/pay.rs")]);
    let unread: Vec<_> = tests.unread.iter().map(|one| one.path.as_str()).collect();
    assert_eq!(unread, ["libs/tax"]);
    let text = site.folders.text_at(&place(), &base, "libs/tax").await;
    let submodule = Some(Text::Submodule(String::new()));
    assert_eq!(text.expect("a look"), submodule);

    // Several at once stay in their order, whatever is between them.
    let paths = [
        "libs/tax",
        "src/none.rs",
        "src/pay.rs",
        "libs/tax",
        "src/pay.rs",
    ];
    let paths = paths.map(String::from);
    let texts = site.folders.texts_at(&place(), &base, &paths).await;
    let pay = Some(Text::Whole(PAY.into()));
    let expected = [submodule.clone(), None, pay.clone(), submodule, pay];
    assert_eq!(texts.expect("a look"), expected);
}

/// GitHub can still show the commit from before our push.
#[tokio::test]
async fn an_older_commit_of_the_work_is_known() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("src/pay.rs", PAY).await;
    let commit = site.commit(&base).await;
    let foreign = Sha("5".repeat(40));
    let is_before = async |old, new| site.folders.is_before(&place(), old, new).await;

    assert_eq!(is_before(&base, &commit).await, Ok(true));
    assert_eq!(is_before(&commit, &base).await, Ok(false));
    assert_eq!(is_before(&foreign, &commit).await, Ok(false));
    assert!(is_before(&base, &foreign).await.is_err(), "ours is gone");
}
