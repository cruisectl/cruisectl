//! GitHub in `cruisectl login`, `logout` and `setup`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::Connection;

use super::super::super::background::tests::engine_of;
use super::*;
use crate::domain::samples::{account, account_on_github, alex, pr, stories};
use crate::domain::{BoardKind, JiraAccount, Pr, Story};
use crate::github::fake as github;
use crate::protocol::{PROTOCOL, ToEngine};
use crate::secrets::SecretStore;
use crate::secrets::github::{GitHubToken, token_for};
use crate::store::{Meta, Store, is_github_marked};

/// Settings with these repos, whose folders have no remote.
fn with_repos(github: &str, repos: &[&str]) -> World {
    let world = known();
    let mut settings = format!("{JIRA}board = 7\n[github]\n{github}\n");
    for repo in repos {
        let folder = world.temp.path().join(repo.replace('/', "-"));
        std::fs::create_dir_all(&folder).expect("create");
        let folder = folder.display();
        let lines = [
            "[[repos]]",
            &format!("path = \"{folder}\""),
            &format!("github = \"{repo}\"\n"),
        ];
        settings += &lines.join("\n");
    }
    world.write(&settings);
    world
}

fn asks_github(world: &World) -> usize {
    world.github.fake.seen().len()
}

#[test]
fn a_token_is_tested_before_it_replaces_the_old_one() {
    let mut world = with_repos("", &["shop/pay"]);

    let outcome = world.run(&["login", "github"], "");

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    assert!(
        outcome.output.contains("Logged in as alex."),
        "{}",
        outcome.output
    );
    assert!(
        !outcome.output.contains("typed-token"),
        "{}",
        outcome.output
    );
    assert_eq!(world.token(Service::Github).as_deref(), Some("typed-token"));

    world.typed = vec!["wrong-token"];
    let error = failure(world.run(&["login", "github"], ""));

    assert!(
        error.starts_with("Nothing was saved. GitHub didn't accept this login."),
        "{error}"
    );
    assert!(!error.contains("wrong-token"), "{error}");
    assert_eq!(world.token(Service::Github).as_deref(), Some("typed-token"));
}

/// Otherwise it could be sent to another host later.
#[test]
fn a_token_is_saved_for_the_host_of_the_settings() {
    let world = with_repos("host = \"example.ghe.com\"\nlogin = \"own\"", &["shop/pay"]);
    let alex = github::Reply::json(200, &json!({"id": 101, "login": "alex"}));
    let github = &world.github.fake;
    github.on("GET", "api.example.ghe.com", "/user", alex);

    let outcome = world.run(&["login", "github"], "");

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    let token_for = |host| {
        let stored = world.store.get(Service::Github);
        token_for(host, stored, &|_| None).expect("a keyring")
    };
    let GitHubToken::Found(token) = token_for("example.ghe.com") else {
        panic!("it is for this host");
    };
    assert_eq!(token.expose(), "typed-token");
    assert!(matches!(token_for("github.com"), GitHubToken::Foreign));
}

#[test]
fn a_token_of_somebody_else_is_not_saved() {
    let world = with_repos("user = \"lena\"", &["shop/pay"]);

    let error = failure(world.run(&["login", "github"], ""));

    assert!(
        error.contains("belongs to alex, but your settings name lena"),
        "{error}"
    );
    assert_eq!(world.token(Service::Github), None);
}

#[test]
fn a_fine_grained_token_warns_at_login() {
    let mut world = with_repos("", &["shop/pay"]);
    world.typed = vec!["github_pat_made-up"];
    world
        .github
        .fake
        .edit(|data| data.let_in("github_pat_made-up", 101, "alex"));

    let outcome = world.run(&["login", "github"], "");

    assert_eq!(outcome.result, Ok(()));
    let said = outcome.output.split_whitespace().collect::<Vec<_>>();
    let said = said.join(" ");
    for part in [
        "may not let a fine-grained token read checks. Then cruisectl says that it can't tell",
        "To start, rerun or cancel workflows, it needs the permission \"Actions: write\".",
    ] {
        assert!(said.contains(part), "{said}");
    }
    assert!(world.token(Service::Github).is_some(), "it still works");
}

/// Otherwise the user would wonder why the new token changes nothing.
#[test]
fn a_login_of_gh_that_goes_first_is_named() {
    let mut world = with_repos("", &["shop/pay"]);
    world.gh = Some("typed-by-gh");
    world
        .github
        .fake
        .edit(|data| data.let_in("typed-by-gh", 102, "lena"));

    let output = world.run(&["login", "github"], "").output;

    assert!(
        output.contains("gh is logged in as lena, and cruisectl uses that first."),
        "{output}"
    );
    let next = "set login = \"own\" below [github] in ";
    assert!(output.contains(next), "there is one already: {output}");
    assert!(output.contains("sync once with :sync"), "{output}");

    let mut world = with_repos("login = \"own\"", &["shop/pay"]);
    world.gh = Some("typed-by-gh");
    let output = world.run(&["login", "github"], "").output;
    assert!(!output.contains("uses that first"), "{output}");
}

#[test]
fn a_running_engine_hears_of_the_token() {
    let world = with_repos("", &["shop/pay"]);
    let engine = engine_of(&world, PROTOCOL, 0, Duration::ZERO);

    let outcome = world.run(&["login", "github"], "");

    assert_eq!(outcome.result, Ok(()));
    let heard = engine.join().expect("engine");
    assert_eq!(heard, Some(ToEngine::LoginChanged(Service::Github)));
}

#[test]
fn a_logout_reaches_the_engine_and_names_gh() {
    let world = with_repos("", &["shop/pay"]);
    world.run(&["login", "github"], "");
    let engine = engine_of(&world, PROTOCOL, 0, Duration::ZERO);

    let outcome = world.run(&["logout", "github"], "");

    let heard = engine.join().expect("engine");
    assert_eq!(heard, Some(ToEngine::LoggedOut(Service::Github)));
    let expected = "Logged out of GitHub.\n\
        If gh is logged in, cruisectl still uses that. To end it too, run: gh auth logout\n";
    assert_eq!(outcome.output, expected);
    assert_eq!(world.token(Service::Github), None);

    let world = with_repos("login = \"own\"", &["shop/pay"]);
    let output = world.run(&["logout", "github"], "").output;
    assert_eq!(output, "You were not logged in to GitHub.\n");
}

#[test]
fn a_logout_without_an_engine_deletes_the_saved_pull_requests() {
    let world = with_repos("", &["shop/pay"]);
    let paths = world.paths();
    paths.create_dirs().expect("folders");
    let mut store = Store::open(&paths.database).expect("store");
    store.replace(&[pr()]).expect("save");
    drop(store);

    let outcome = world.run(&["logout", "github"], "");

    assert_eq!(outcome.result, Ok(()));
    let store = Store::open(&paths.database).expect("store");
    assert!(store.load::<Pr>().expect("load").items.is_empty());
}

fn save_story_of(account: JiraAccount, paths: &Paths) {
    let mut store = Store::open(&paths.database).expect("store");
    let meta = Meta {
        columns: Vec::new(),
        me: alex(),
        board: BoardKind::default(),
        synced_at: None,
        account: Some(account),
    };
    let saved = store.save_board(&meta, &[], &stories()[..1]);
    saved.expect("save");
}

/// The board of Jira has a login of its own.
#[test]
fn a_logout_without_an_engine_deletes_the_saved_issues_too() {
    for (account, left) in [(account_on_github(), 0), (account(), 1)] {
        let world = with_repos("", &["shop/pay"]);
        let paths = world.paths();
        paths.create_dirs().expect("folders");
        save_story_of(account, &paths);

        let outcome = world.run(&["logout", "github"], "");

        assert_eq!(outcome.result, Ok(()));
        let store = Store::open(&paths.database).expect("store");
        assert_eq!(store.load::<Story>().expect("load").items.len(), left);
    }
}

/// It can crash before it has deleted anything.
#[test]
fn a_logout_leaves_a_note_for_the_next_start() {
    let world = with_repos("", &["shop/pay"]);
    let paths = world.paths();
    paths.create_dirs().expect("folders");
    drop(Store::open(&paths.database).expect("store"));
    let engine = engine_of(&world, PROTOCOL, 0, Duration::ZERO);

    let outcome = world.run(&["logout", "github"], "");

    assert_eq!(outcome.result, Ok(()));
    engine.join().expect("engine");
    assert!(is_github_marked(&paths.database));

    std::fs::remove_file(&paths.socket).expect("remove");
    assert_eq!(world.run(&["logout", "github"], "").result, Ok(()));
    assert!(!is_github_marked(&paths.database), "all is done");
}

#[test]
fn a_logout_says_what_the_next_start_still_deletes() {
    let world = with_repos("", &["shop/pay"]);
    let paths = world.paths();
    paths.create_dirs().expect("folders");
    drop(Store::open(&paths.database).expect("store"));
    let other = Connection::open(&paths.database).expect("open");
    other.execute_batch("BEGIN IMMEDIATE").expect("lock");

    let error = failure(world.run(&["logout", "github", "--profile", "work"], ""));

    let end = " The next start of cruisectl tries again. To do it now, \
               run: cruisectl logout github --profile work";
    assert!(error.ends_with(end), "{error}");

    // Nobody deletes those at a start.
    std::fs::write(paths.data_dir.join("read-only"), "no folder").expect("write");
    let error = failure(world.run(&["logout", "github"], ""));
    assert!(!error.contains("next start"), "{error}");
}

/// A file as it opened in the editor. Returns the folder of all of them.
fn with_a_copy(world: &World) -> PathBuf {
    let paths = world.paths();
    paths.create_dirs().expect("folders");
    let copies = paths.data_dir.join("read-only");
    let copy = copies.join(format!("f00d-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&copy).expect("create");
    std::fs::write(copy.join("retry.rs"), "sleep(5)").expect("write");
    copies
}

fn count_in(folder: &Path) -> usize {
    std::fs::read_dir(folder).expect("a folder").count()
}

#[test]
fn a_logout_without_an_engine_deletes_the_files_for_the_editor() {
    for has_database in [false, true] {
        let world = with_repos("", &["shop/pay"]);
        let copies = with_a_copy(&world);
        let database = world.paths().database;
        if has_database {
            drop(Store::open(&database).expect("store"));
        }

        assert_eq!(world.run(&["logout", "jira"], "").result, Ok(()));
        assert_eq!(count_in(&copies), 1, "Jira has nothing to do with them");
        assert_eq!(world.run(&["logout", "github"], "").result, Ok(()));
        assert_eq!(count_in(&copies), 0, "{has_database}");
        assert_eq!(database.exists(), has_database);
    }
}

#[test]
fn a_logout_says_if_files_for_the_editor_are_left() {
    let world = with_repos("", &["shop/pay"]);
    let paths = world.paths();
    paths.create_dirs().expect("folders");
    let copies = paths.data_dir.join("read-only");
    std::fs::write(&copies, "no folder").expect("write");

    let error = failure(world.run(&["logout", "github", "--profile", "work"], ""));
    let start = "There was no token in the keyring, but the saved files for the editor are still \
                 on the disk: ";
    let end = " To delete them, run: cruisectl logout github --profile work";
    assert!(error.starts_with(start) && error.ends_with(end), "{error}");

    std::fs::write(&paths.database, "no database").expect("write");
    let error = failure(world.run(&["logout", "github"], ""));
    let both = "the saved pull requests and files for the editor are still on the disk: ";
    assert!(error.contains(both), "{error}");

    world.write("[issues]\nrepos = [\"shop/pay\"]\n");
    let error = failure(world.run(&["logout", "github"], ""));
    let all = "the saved pull requests, issues and files for the editor are still on the disk: ";
    assert!(error.contains(all), "{error}");
}

#[test]
fn a_logout_names_the_issues_that_are_left() {
    let world = with_repos("", &["shop/pay"]);
    world.write("[issues]\nrepos = [\"shop/pay\"]\n");
    let paths = world.paths();
    paths.create_dirs().expect("folders");
    std::fs::write(&paths.database, "no database").expect("write");

    let error = failure(world.run(&["logout", "github"], ""));

    let left = "the saved pull requests and issues are still on the disk: ";
    assert!(error.contains(left), "{error}");
}

/// The settings can name Jira again by now.
#[test]
fn a_logout_finds_out_what_is_left_from_the_board() {
    let issues = "the saved pull requests and issues are still on the disk: ";
    let only_prs = "the saved pull requests are still on the disk: ";
    for (account, left) in [(account_on_github(), issues), (account(), only_prs)] {
        let world = with_repos("", &["shop/pay"]);
        let paths = world.paths();
        paths.create_dirs().expect("folders");
        save_story_of(account, &paths);
        let other = Connection::open(&paths.database).expect("open");
        other.execute_batch("BEGIN IMMEDIATE").expect("lock");

        let error = failure(world.run(&["logout", "github"], ""));

        assert!(error.contains(left), "{error}");
    }
}

/// The setup adds an account to settings that have repos already.
fn set_up(github: &str, repos: &[&str]) -> (World, String) {
    let world = with_repos(github, repos);
    let settings = world.settings().replace(&format!("{JIRA}board = 7\n"), "");
    world.write(&settings);
    (world, settings)
}

#[test]
fn setup_says_as_whom_github_is_used_and_what_it_can_not_read() {
    let (mut world, _) = set_up("", &["shop/pay", "shop/web"]);
    world.gh = Some("typed-by-gh");
    world
        .github
        .fake
        .edit(|data| data.let_in("typed-by-gh", 102, "lena"));

    let outcome = world.run(&["setup"], ANSWERS);

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    let expected = "GitHub is connected as lena, with the login of gh.\n\
        shop/web can't be read: Not found, or your login may not see it.\n";
    assert!(outcome.output.contains(expected), "{}", outcome.output);
    assert!(
        outcome
            .output
            .ends_with("To see your board, run: cruisectl\n"),
        "{}",
        outcome.output
    );
}

/// Jira works without it, so this is no failure.
#[test]
fn setup_goes_on_without_github() {
    let (world, _) = set_up("", &["shop/pay"]);

    let outcome = world.run(&["setup"], ANSWERS);

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    let expected = "GitHub is not connected yet. gh isn't installed.";
    assert!(outcome.output.contains(expected), "{}", outcome.output);
    assert!(
        outcome.output.contains("Jira is connected."),
        "{}",
        outcome.output
    );
}

#[test]
fn setup_leaves_github_alone_without_a_repo_there() {
    let world = known();

    let outcome = world.run(&["setup"], ANSWERS);

    assert!(!outcome.output.contains("GitHub is"), "{}", outcome.output);
    assert_eq!(asks_github(&world), 0);
}

/// Whoever follows it has settings that work.
#[test]
fn the_advice_for_settings_without_github_is_a_whole_table() {
    let mut world = with_settings(JIRA);
    world.gh = Some("typed-by-gh");
    world
        .github
        .fake
        .edit(|data| data.let_in("typed-by-gh", 102, "lena"));

    let output = world.run(&["login", "github"], "").output;

    let lines = "[github]\nlogin = \"own\"\n";
    assert!(output.contains(lines), "{output}");
    let settings = format!("{}\n{lines}", world.settings());
    let config = crate::config::Config::parse(&settings, None).expect("fine");
    assert_eq!(config.github.token, crate::config::TokenFrom::Own);
}

/// The settings can name another host than the one it was made for.
#[test]
fn setup_sends_a_token_to_no_other_host() {
    let (world, settings) = set_up("login = \"own\"", &["shop/pay"]);
    world.run(&["login", "github"], "");
    let before = asks_github(&world);
    let other = "[github]\nhost = \"example.ghe.com\"";
    world.write(&settings.replace("[github]", other));

    let outcome = world.run(&["setup"], ANSWERS);

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    let text = "The token in your keyring is for another host.";
    assert!(outcome.output.contains(text), "{}", outcome.output);
    assert_eq!(asks_github(&world), before);
}

#[test]
fn setup_does_not_call_a_locked_keyring_empty() {
    for login in ["login = \"own\"", ""] {
        let (mut world, _) = set_up(login, &["shop/pay"]);
        world.store = Arc::new(MemoryStore::broken());
        world.env = Some((VARIABLE, "typed-token"));

        let outcome = world.run(
            &["setup"],
            "1\nexample.atlassian.net\nalex@example.com\n\npay\n\n",
        );

        let output = format!("{} {:?}", outcome.output, outcome.result);
        let github = output.split_once("Asking GitHub").map(|(_, rest)| rest);
        let github = github.unwrap_or(&output);
        assert!(github.contains("Could not reach your keyring."), "{output}");
        assert!(github.contains("CRUISECTL_GITHUB_TOKEN"), "{output}");
        assert!(!github.contains("There is no token"), "{output}");
    }
}

/// Whoever has Jira already wants to know it too.
#[test]
fn setup_with_a_board_checks_github() {
    let mut world = with_repos("", &["shop/pay", "shop/web"]);
    world.save("old-token");
    world.gh = Some("typed-by-gh");
    world
        .github
        .fake
        .edit(|data| data.let_in("typed-by-gh", 102, "lena"));
    let before = world.settings();

    let outcome = world.run(&["setup"], "\n");

    assert_eq!(outcome.result, Ok(()), "{}", outcome.output);
    let expected = "Your settings have a Jira board already. \
        For a new token, run: cruisectl login jira\n\
        Folder to search for more repos, such as ~/work (Enter to skip): \
        You can add [[repos]] to the file later.\n\
        Asking GitHub...\n\
        GitHub is connected as lena, with the login of gh.\n\
        shop/web can't be read: Not found, or your login may not see it.\n";
    assert_eq!(outcome.output, expected);
    assert_eq!(world.settings(), before);
    assert!(world.jira.paths().is_empty());
}
