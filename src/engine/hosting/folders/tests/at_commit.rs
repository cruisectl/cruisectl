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
    ] {
        symlink(to, folder.join(name)).expect("link");
    }
    let commit = site.commit(&base).await;

    let proposals = [proposal(&commit, "tests/pay.rs")];
    let tests = site.folders.tests_at(&place(), &commit, &proposals).await;

    let tests = tests.expect("a look");
    assert_eq!(tests.found, [found("tests/pay.rs")]);
    // Both could have the same test, for all that anybody knows.
    let unread: Vec<_> = tests.unread.iter().map(|one| one.path.as_str()).collect();
    assert_eq!(unread, ["tests/chain.rs", "tests/out.rs"]);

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
