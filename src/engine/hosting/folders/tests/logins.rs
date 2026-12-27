//! The login of an agent never gets into a commit or to GitHub.

use super::*;

const VALUE: &str = "made-up-value-0123456789";
const WORK: &str = "00000000-0000-0000-0000-000000000007";

fn home_of(site: &Site, program: &str) -> PathBuf {
    site.world.path("works/agent-homes").join(program)
}

/// As if an agent with this program had worked here. Each keeps its login in its own form.
fn had_login(site: &Site, program: &str) {
    let login = match program {
        "claude" => format!(r#"{{"claudeAiOauth":{{"accessToken":"{VALUE}"}}}}"#),
        "opencode" => format!(r#"[{{"value":{{"type":"key","key":"{VALUE}"}}}}]"#),
        _ => format!(r#"{{"auth_mode":"apikey","OPENAI_API_KEY":"{VALUE}"}}"#),
    };
    let home = home_of(site, program);
    let own = home.join("works").join(WORK);
    fs::create_dir_all(&own).expect("folder");
    fs::create_dir_all(home.join("login")).expect("folder");
    fs::write(home.join("login/.credentials.json"), login).expect("write");
    if program == "opencode" {
        fs::write(own.join("had-key"), "").expect("write");
    }
}

/// Without the login in it, since the user sees it.
fn refused<T: std::fmt::Debug>(result: Result<T, Failure>) -> String {
    let failure = result.expect_err("it has the login");
    assert!(!failure.again, "{failure:?}");
    assert!(!failure.why.contains(VALUE), "{failure:?}");
    failure.why
}

#[tokio::test]
async fn no_file_with_the_login_is_committed() {
    for program in ["claude", "opencode", "codex"] {
        let site = Site::new().await;
        let base = site.make().await;
        had_login(&site, program);
        site.write("src/new.rs", &format!("let key = \"{VALUE}\";"))
            .await;
        let tree = site.folders.tree(&place()).await.expect("tree");

        // As soon as the agent has ended, and before the commit.
        let after = refused(site.folders.tree_of_agent(&place()).await);
        let committed = site.folders.commit(&place(), &base, &tree, "Round").await;

        let why = "Your login for agents is in a file. Take it out, or drop this work. The file \
             is src/new.rs";
        assert_eq!((&*after, &*refused(committed)), (why, why), "{program}");
        let newest = site.folders.newest(&place()).await.expect("a look");
        assert_eq!(newest.commit, base, "{program}");
    }
}

#[tokio::test]
async fn harmless_work_of_an_agent_goes_on() {
    let site = Site::new().await;
    let base = site.make().await;
    had_login(&site, "claude");
    site.write("new.rs", "harmless").await;
    let tree = site.folders.tree(&place()).await;
    assert_eq!(site.folders.tree_of_agent(&place()).await, tree);
    let commit = site.commit(&base).await;
    assert_eq!(site.folders.push(&place(), &commit).await, Ok(()));
    assert_eq!(site.on_github(BRANCH), Some(commit));
}

/// The newest files don't have it any more, but it would go to GitHub all the same.
#[tokio::test]
async fn no_earlier_commit_with_the_login_is_pushed() {
    for program in ["claude", "opencode", "codex"] {
        let site = Site::new().await;
        let base = site.make().await;
        site.write("new.rs", VALUE).await;
        let guilty = site.commit(&base).await;
        site.write("new.rs", "harmless").await;
        let head = site.commit(&guilty).await;
        // Only now does anybody know it, such as after it was renewed.
        had_login(&site, program);

        let why = refused(site.folders.push(&place(), &head).await);

        assert_eq!(
            why,
            format!(
                "Your login for agents is in the commit {}, so it can't be pushed. Drop this work, \
                 and hand the story over again",
                &guilty.0[..8]
            )
        );
        assert_eq!(site.on_github(BRANCH), None, "{program}");
        site.write("more.rs", "harmless").await;
        let tree = site.folders.tree(&place()).await.expect("tree");
        let next = site.folders.commit(&place(), &head, &tree, "Round").await;
        assert_eq!(refused(next), why);
    }
}

#[tokio::test]
async fn neither_a_name_nor_a_message_takes_the_login_along() {
    let site = Site::new().await;
    let base = site.make().await;
    had_login(&site, "claude");
    site.write("new.rs", "harmless").await;
    let tree = site.folders.tree(&place()).await.expect("tree");
    let message = format!("Round\n\n{VALUE}");
    let committed = site.folders.commit(&place(), &base, &tree, &message).await;
    let why = refused(committed);
    assert!(why.contains("the message of the commit"), "{why}");

    // The path isn't shown either.
    site.write(&format!("deep/{VALUE}/new.rs"), VALUE).await;
    let tree = site.folders.tree(&place()).await.expect("tree");
    let committed = site.folders.commit(&place(), &base, &tree, "Round").await;
    let why = refused(committed);
    assert!(why.contains("the name of a file"), "{why}");
}

/// Nobody may take silence for a no.
#[tokio::test]
async fn without_the_login_nobody_can_tell() {
    for program in ["claude", "opencode", "codex"] {
        let site = Site::new().await;
        let base = site.make().await;
        had_login(&site, program);
        site.write("new.rs", "harmless").await;
        let head = site.commit(&base).await;
        site.write("new.rs", "more").await;
        let tree = site.folders.tree(&place()).await.expect("tree");
        fs::remove_dir_all(home_of(&site, program).join("login")).expect("remove");

        let committed = site.folders.commit(&place(), &head, &tree, "Round").await;
        let pushed = site.folders.push(&place(), &head).await;

        for why in [refused(committed), refused(pushed)] {
            assert!(why.starts_with("Log in for agents again"), "{why}");
        }
        assert_eq!(site.on_github(BRANCH), None, "{program}");
    }
}

/// Everybody can read that already, and the user could do nothing about it.
#[tokio::test]
async fn what_main_has_does_not_stop_a_merge() {
    let site = Site::new().await;
    let base = site.make().await;
    had_login(&site, "claude");
    site.write("total.rs", "ours\n").await;
    let head = site.commit(&base).await;
    site.main_moves("known.rs", VALUE);
    site.main_moves("total.rs", "theirs\n");
    let merged = site.folders.merge_main(&place(), &head).await;
    assert!(matches!(merged, Ok(Merged::Conflict { .. })), "{merged:?}");
    site.write("total.rs", "ours\ntheirs\n").await;

    let commit = site.commit(&head).await;

    assert_eq!(site.folders.push(&place(), &commit).await, Ok(()));
}
