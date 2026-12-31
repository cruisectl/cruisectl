use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use super::world::{BRANCH, World, environment};
use crate::git::program::Times;
use crate::git::{Git, GitError};

async fn find(world: &World, path: &OsStr) -> Result<Git, GitError> {
    let environment = environment(&world.root, &[("PATH", path)]);
    Git::with_environment(environment, Times::default()).await
}

#[tokio::test]
async fn an_old_git_is_refused_with_its_version() {
    let world = World::new().await;
    let cases = [
        ("git version 2.33.8", Some("2.33.8")),
        ("git version 1.99", Some("1.99")),
        ("something else", Some("something else")),
        ("git version 2.34.0", None),
        ("git version 2.39.5 (Apple Git-154)", None),
        ("git version 3.0.0-rc1", None),
    ];
    for (answer, refused) in cases {
        world.script("bin/git", &format!("echo '{answer}'"));
        let found = find(&world, world.path("bin").as_os_str()).await;
        let expected = refused.map(|found| GitError::TooOld {
            found: found.to_string(),
        });
        assert_eq!(found.err(), expected, "{answer}");
    }
}

#[tokio::test]
async fn a_missing_git_is_named() {
    let world = World::new().await;
    let found = find(&world, world.path("bin").as_os_str()).await;
    assert_eq!(found.err(), Some(GitError::NotInstalled));

    // A repo could put a program into the folder that Git starts in.
    let found = find(&world, OsStr::new(".:bin:")).await;
    assert_eq!(found.err(), Some(GitError::NotInstalled));
}

#[tokio::test]
async fn a_lock_is_waited_for() {
    let world = World::new().await;
    world.colleague_pushes("main");
    let lock = world.path("data/git/stores/shop/pay/refs/heads/main.lock");
    fs::write(&lock, "").expect("lock");
    let unlock = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        fs::remove_file(&lock).expect("unlock");
    };

    let (fetched, ()) = tokio::join!(world.folders.store().fetch(), unlock);

    fetched.expect("should fetch");
}

#[tokio::test]
async fn a_lock_that_stays_is_named_and_not_deleted() {
    let world = World::new().await;
    world.colleague_pushes("main");
    let lock = world.path("data/git/stores/shop/pay/refs/heads/main.lock");
    fs::write(&lock, "").expect("lock");
    let start = Instant::now();

    let error = world.folders.store().fetch().await;

    assert!(
        matches!(&error, Err(GitError::InUse(file)) if file.ends_with("main.lock")),
        "{error:?}"
    );
    assert!(start.elapsed() >= Duration::from_secs(4));
    assert!(lock.exists());
}

/// Git 2.53 only says this about a branch that is locked, or that somebody else has
/// made at the same moment.
const EXISTS: &str = "error: fetching ref refs/heads/main failed: reference already exists";

/// Any Git says it like Git 2.53.
async fn say_only_that_it_exists(world: &mut World) {
    let script = format!(
        "case \" $* \" in *' fetch '*) ;; *) exec \"$git\" \"$@\";; esac\n\
         said=$(\"$git\" \"$@\" 2>&1) && exit\n\
         case $said in *main.lock*) said='{EXISTS}';; esac\n\
         echo \"$said\" >&2; exit 1"
    );
    world.run_before_git(&script).await;
}

#[tokio::test]
async fn a_lock_that_git_does_not_name_is_waited_for() {
    let mut world = World::new().await;
    say_only_that_it_exists(&mut world).await;
    world.colleague_pushes("main");
    let lock = world.path("data/git/stores/shop/pay/refs/heads/main.lock");
    fs::write(&lock, "").expect("lock");
    let unlock = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        fs::remove_file(&lock).expect("unlock");
    };

    let (fetched, ()) = tokio::join!(world.folders.store().fetch(), unlock);

    fetched.expect("should fetch");
}

#[tokio::test]
async fn a_lock_that_git_does_not_name_is_named_if_it_stays() {
    let mut world = World::new().await;
    say_only_that_it_exists(&mut world).await;
    world.colleague_pushes("main");
    let lock = world.path("data/git/stores/shop/pay/refs/heads/main.lock");
    fs::write(&lock, "").expect("lock");

    let error = world.folders.store().fetch().await;

    assert!(
        matches!(&error, Err(GitError::InUse(file)) if Path::new(file) == lock),
        "{error:?}"
    );
    assert!(lock.exists());
}

/// Then there is no lock to wait for, and a second try knows that it is there.
#[tokio::test]
async fn a_branch_that_exists_already_is_fetched_once_more_and_no_more() {
    let mut world = World::new().await;
    let [calls, failures] = ["calls", "failures"].map(|name| world.path(name));
    fs::write(&failures, "0").expect("write");
    let script = format!(
        "case \" $* \" in *' fetch '*) echo call >>'{0}'\n\
         [ $(wc -l <'{0}') -gt $(cat '{1}') ] || {{ echo '{EXISTS}' >&2; exit 1; }};; esac\n\
         exec \"$git\" \"$@\"",
        calls.display(),
        failures.display()
    );
    world.run_before_git(&script).await;
    for (failing, works) in [("1", true), ("9", false)] {
        fs::write(&failures, failing).expect("write");
        fs::write(&calls, "").expect("write");

        let fetched = world.folders.store().fetch().await;

        match fetched {
            Ok(()) => assert!(works),
            Err(GitError::Failed(why)) => {
                assert!(!works && why.ends_with("reference already exists"), "{why}");
            }
            Err(error) => panic!("{error:?}"),
        }
        let calls = fs::read_to_string(&calls).expect("calls").lines().count();
        assert_eq!(calls, 2);
    }
}

#[tokio::test]
async fn a_push_that_hangs_is_stopped() {
    let mut world = World::new().await;
    let folder = world.create().await;
    let ssh = world.script("bin/hang", "sleep 600");
    let away = format!(
        "[core]\nsshCommand = {}\n[url \"example.invalid:\"]\ninsteadOf = {}/",
        ssh.display(),
        world.root.display()
    );
    let times = Times {
        remote: Duration::from_millis(500),
        ..Times::default()
    };
    let git = Git::with_environment(environment(&world.root, &[]), times).await;
    world.git = git.expect("git");
    world.start_again().await;
    world.append("home/settings", &away);

    assert_eq!(world.push(&folder).await, Err(GitError::RemoteTooSlow));

    assert_eq!(world.leftovers(), 0);
}

#[tokio::test]
async fn variables_that_change_what_git_does_are_not_passed_on() {
    let mut world = World::new().await;
    let trap = world.script(
        "bin/trap",
        &format!("touch '{}'", world.path("marker").display()),
    );
    let elsewhere = world.path("elsewhere");
    let (trap, elsewhere) = (trap.as_os_str(), elsewhere.as_os_str());
    let more: [(&str, &OsStr); 11] = [
        ("GIT_DIR", elsewhere),
        ("GIT_WORK_TREE", elsewhere),
        ("GIT_INDEX_FILE", elsewhere),
        ("GIT_OBJECT_DIRECTORY", elsewhere),
        ("GIT_NAMESPACE", OsStr::new("elsewhere")),
        ("GIT_CONFIG_COUNT", OsStr::new("1")),
        ("GIT_CONFIG_KEY_0", OsStr::new("core.fsmonitor")),
        ("GIT_CONFIG_VALUE_0", trap),
        ("GIT_EXTERNAL_DIFF", trap),
        ("GIT_ASKPASS", trap),
        ("GIT_TRACE", elsewhere),
    ];
    world.link_with(&more, Times::default()).await;

    let folder = world.pushed().await;
    world.remove(&folder).await.expect("remove");

    assert!(world.has_branch("remote", BRANCH));
    assert!(!world.path("marker").exists() && !world.path("elsewhere").exists());
}

#[tokio::test]
async fn the_installed_git_is_found() {
    let found: Result<Git, GitError> = Git::find().await;
    assert!(found.is_ok(), "{found:?}");
    let empty: Vec<(OsString, OsString)> = Vec::new();
    let found = Git::with_environment(empty, Times::default()).await;
    assert_eq!(found.err(), Some(GitError::NotInstalled));
}
