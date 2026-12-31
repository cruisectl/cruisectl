//! The login of an agent never gets into a commit or to GitHub.

use super::*;
use crate::agent::made_up::noted;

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
    noted(&site.world.path("works"), program, WORK, VALUE);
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
        let committed = site
            .folders
            .commit(&place(), &base, &tree, "Round", &[])
            .await;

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
        let next = site
            .folders
            .commit(&place(), &head, &tree, "Round", &[])
            .await;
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
    let committed = site
        .folders
        .commit(&place(), &base, &tree, &message, &[])
        .await;
    let why = refused(committed);
    assert!(why.contains("the message of the commit"), "{why}");

    // The path isn't shown either.
    site.write(&format!("deep/{VALUE}/new.rs"), VALUE).await;
    let tree = site.folders.tree(&place()).await.expect("tree");
    let committed = site
        .folders
        .commit(&place(), &base, &tree, "Round", &[])
        .await;
    let why = refused(committed);
    assert!(why.contains("the name of a file"), "{why}");
}

/// Nobody may take silence for a no.
#[tokio::test]
async fn without_the_notes_about_the_logins_nobody_can_tell() {
    for program in ["claude", "opencode", "codex"] {
        let site = Site::new().await;
        let base = site.make().await;
        had_login(&site, program);
        site.write("new.rs", "harmless").await;
        let head = site.commit(&base).await;
        site.write("new.rs", "more").await;
        let tree = site.folders.tree(&place()).await.expect("tree");
        let own = home_of(&site, program).join("works").join(WORK);
        fs::write(own.join("had-logins"), "broken").expect("write");

        let committed = site
            .folders
            .commit(&place(), &head, &tree, "Round", &[])
            .await;
        let pushed = site.folders.push(&place(), &head).await;

        for why in [refused(committed), refused(pushed)] {
            assert!(
                why.contains("which logins the agents of this work had"),
                "{why}"
            );
        }
        assert_eq!(site.on_github(BRANCH), None, "{program}");
    }
}

/// Turning off the computer helps nobody to get it out.
#[tokio::test]
async fn what_was_refused_once_stays_so_after_a_new_start() {
    for program in ["claude", "opencode", "codex"] {
        let site = Site::new().await;
        let base = site.make().await;
        had_login(&site, program);
        site.write("src/new.rs", VALUE).await;
        let tree = site.folders.tree(&place()).await.expect("tree");
        let before = refused(site.folders.tree_of_agent(&place()).await);
        // The user logs in with something else, and starts the engine anew.
        let login = home_of(&site, program).join("login/.credentials.json");
        fs::write(login, r#"[{"key":"another-made-up-98765432"}]"#).expect("write");

        let anew = folders(&site.world, &site.settings);

        assert_eq!(refused(anew.tree_of_agent(&place()).await), before);
        let committed = anew.commit(&place(), &base, &tree, "Round", &[]).await;
        assert_eq!(refused(committed), before, "{program}");
        // As if somebody had committed it all the same.
        site.world.git_in(site.folder().await, &["add", "."]);
        site.world
            .git_in(site.folder().await, &["commit", "-qm", "x"]);
        let newest = anew.newest(&place()).await.expect("a look");
        let why = refused(anew.push(&place(), &newest.commit).await);
        assert!(why.contains("in the commit"), "{why}");
        assert_eq!(site.on_github(BRANCH), None, "{program}");
    }
}

/// Or the tests would run on it, and show it.
#[tokio::test]
async fn a_folder_with_the_login_is_not_given_back() {
    let site = Site::new().await;
    let base = site.make().await;
    had_login(&site, "claude");
    site.write("src/new.rs", VALUE).await;
    let after = refused(site.folders.tree_of_agent(&place()).await);
    let given = site.folders.given_back(&place(), &base).await;
    assert_eq!(refused(given), after);

    site.write("src/new.rs", "harmless").await;
    let given = site.folders.given_back(&place(), &base).await;
    assert_eq!(
        given.map(|back| back.files),
        site.folders.tree(&place()).await
    );
}

/// Cleaning the name for the screen would make the login whole.
#[tokio::test]
async fn no_refusal_shows_the_login() {
    let site = Site::new().await;
    site.make().await;
    had_login(&site, "claude");
    let name = VALUE.replace("up", "u\u{200b}p");
    for text in [VALUE, "harmless"] {
        site.write(&format!("deep/{name}/new.rs"), text).await;
        let why = refused(site.folders.tree_of_agent(&place()).await);
        assert!(why.contains("the name of a file"), "{why}");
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

/// As if an agent had kept it while it tried the app.
fn had_picture(site: &Site, picture: &[u8]) -> PathBuf {
    let folder = site.world.path("works/trials").join(WORK);
    fs::create_dir_all(&folder).expect("folder");
    fs::write(folder.join("1.png"), picture).expect("write");
    folder
}

/// The search asks about empty texts too.
#[tokio::test]
async fn an_empty_file_that_a_crash_left_stops_no_push() {
    let site = Site::new().await;
    let base = site.make().await;
    let folder = had_picture(&site, b"a picture");
    fs::write(folder.join("2.0000.new"), "").expect("write");
    site.write("new.rs", "harmless").await;
    let commit = site.commit(&base).await;
    let pushed = site.folders.push(&place(), &commit).await;
    assert!(pushed.is_ok(), "{pushed:?}");
}

/// It can show data that is only good for tests. The writer gets a copy of it, and could put
/// that into the repo.
#[tokio::test]
async fn no_picture_of_a_trial_goes_to_github() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("docs/other.png", "another picture").await;
    site.write("docs/shop.png", "a picture").await;
    let guilty = site.commit(&base).await;
    had_picture(&site, b"a picture");

    let why = refused(site.folders.push(&place(), &guilty).await);
    assert_eq!(
        why,
        format!(
            "A picture that only this computer may have, from a trial of the app, is in the commit \
             {}, so it can't be pushed. Drop this work, and hand the story over again",
            &guilty.0[..8]
        )
    );
    assert_eq!(site.on_github(BRANCH), None);
}

#[tokio::test]
async fn no_picture_of_a_trial_is_committed() {
    let site = Site::new().await;
    let base = site.make().await;
    had_picture(&site, b"a picture");
    site.write("docs/other.png", "b picture").await;
    let head = site.commit(&base).await;
    site.write("docs/shop.png", "a picture").await;
    let tree = site.folders.tree(&place()).await.expect("tree");
    let committed = site
        .folders
        .commit(&place(), &head, &tree, "Round", &[])
        .await;
    assert_eq!(
        refused(committed),
        "A picture that only this computer may have, from a trial of the app, is in a file. Take \
         it out, or drop this work. The file is docs/shop.png"
    );
}

/// Nobody may take silence for a no.
#[tokio::test]
async fn without_a_look_at_the_pictures_nothing_is_committed() {
    let site = Site::new().await;
    let base = site.make().await;
    let folder = had_picture(&site, b"a picture");
    fs::remove_dir_all(&folder).expect("delete");
    fs::write(&folder, "no folder").expect("write");
    site.write("new.rs", "harmless").await;
    let tree = site.folders.tree(&place()).await.expect("tree");
    let committed = site
        .folders
        .commit(&place(), &base, &tree, "Round", &[])
        .await;
    let failure = committed.expect_err("nobody could look");
    assert!(failure.again, "{failure:?}");
    assert!(failure.why.contains("a picture of a trial"), "{failure:?}");
}
