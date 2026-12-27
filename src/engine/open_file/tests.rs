use std::io::Write;
use std::os::unix::fs::symlink;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use async_trait::async_trait;
use jiff::Timestamp;
use tempfile::TempDir;

use super::*;
use crate::cli::Service;
use crate::config::Config;
use crate::demo;
use crate::domain::{Content, Pr, PrId, Subject};
use crate::git::tests::world::World;
use crate::github::patch;
use crate::ports::{GitHub, GitHubAsk, GitHubFetched, PortError, Ports, PrTexts};
use crate::store::Store;

const PATH: &str = "src/tax.rs";
const LINE: &str = "    let tax = net * rate;";
const CODE: &str = "fn tax() {\n    let tax = net * rate;\n}\n";
/// What GitHub has.
const THERE: &[u8] = b"fn tax() {\n    let tax = net * rate;\n}\n// from GitHub\n";

/// GitHub with one file, which notes what it was asked for.
struct Site {
    file: Result<Vec<u8>, PortError>,
    asked: Mutex<Vec<(String, String)>>,
}

fn no<T>() -> Result<T, PortError> {
    Err(PortError::Offline)
}

#[async_trait]
impl GitHub for Site {
    async fn fetch(&self, _: &GitHubAsk) -> Result<GitHubFetched, PortError> {
        no()
    }

    async fn pr(&self, _: &PrId) -> Result<Option<Pr>, PortError> {
        no()
    }

    async fn look(&self, _: &Subject) -> Result<Content, PortError> {
        no()
    }

    async fn pr_texts(&self, _: &PrId) -> Result<PrTexts, PortError> {
        no()
    }

    async fn file_at(&self, _: &PrId, commit: &Sha, path: &str) -> Result<Vec<u8>, PortError> {
        let asked = (commit.0.clone(), path.to_string());
        self.asked.lock().expect("lock").push(asked);
        self.file.clone()
    }
}

/// An engine, and a user with a repo that is at the commit of the pull request.
struct Setup {
    world: World,
    data: TempDir,
    site: Arc<Site>,
    engine: Engine,
}

impl Setup {
    async fn new() -> Self {
        Self::with(Ok(THERE.into())).await
    }

    async fn with(file: Result<Vec<u8>, PortError>) -> Self {
        let world = World::new().await;
        world.write(&format!("repo/{PATH}"), CODE);
        world.git_in("repo", &["commit", "--quiet", "-am", "tax"]);
        let data = TempDir::new().expect("temp dir");
        let site = Arc::new(Site {
            file,
            asked: Mutex::default(),
        });
        let ports = Ports {
            github: site.clone(),
            ..demo::ports(Timestamp::now())
        };
        let store = Store::open(&data.path().join("test.db")).expect("store");
        let engine = Engine::new(ports, store, false);
        let setup = Self {
            world,
            data,
            site,
            engine,
        };
        setup.engine.set_code_files(setup.files_of("repo"));
        setup
    }

    /// For a user whose settings name this folder.
    fn files_of(&self, folder: &str) -> CodeFiles {
        let text = format!(
            "[[repos]]\npath = {:?}\ngithub = \"Shop/Pay\"\n",
            self.world.path(folder)
        );
        let config = Config::parse(&text, None).expect("settings");
        let settings = Arc::new(move |_| Ok(config.clone()));
        CodeFiles::new(self.data.path(), Some(settings)).with_git(self.world.git.clone())
    }

    /// Commits the file with this text, as it is.
    fn commit(&self, text: &str) {
        self.world.write(&format!("repo/{PATH}"), text);
        let words = ["-c", "core.autocrlf=false", "commit", "--quiet", "-am", "x"];
        self.world.git_in("repo", &words);
    }

    fn wish(&self) -> FileWish {
        FileWish {
            pr: PrId {
                repo: "shop/pay".into(),
                number: 7,
            },
            head: Sha(self.world.commit_of("repo", "HEAD").to_string()),
            path: PATH.into(),
            line: 2,
            text: Some(LINE.into()),
        }
    }

    async fn open(&self, wish: FileWish) -> FoundFile {
        self.engine.open_file(wish).await.expect("a file")
    }

    /// Opens the usual line, which has to give a copy, and returns why.
    async fn why_copied(&self, wish: FileWish) -> String {
        let commit = wish.head.0[..7].to_string();
        let found = self.open(wish).await;
        assert_eq!(fs::read(&found.path).expect("the copy"), THERE);
        let copy = found.copy.expect("a reason");
        let start = format!("This is a read-only copy of commit {commit}, because ");
        copy.strip_prefix(&start).expect("the start").to_string()
    }

    fn copies(&self) -> Vec<PathBuf> {
        let entries = fs::read_dir(self.data.path().join(COPIES));
        let entries = entries.into_iter().flatten();
        entries.map(|entry| entry.expect("entry").path()).collect()
    }
}

#[tokio::test]
async fn the_file_of_the_user_opens_if_it_is_at_the_same_commit() {
    let setup = Setup::new().await;
    let found = setup.open(setup.wish()).await;

    let path = setup.world.path("repo").join(PATH);
    let expected = FoundFile {
        path: path.to_str().expect("text").into(),
        line: 2,
        copy: None,
    };
    assert_eq!(found, expected);
    assert_eq!(*setup.site.asked.lock().expect("lock"), []);
    assert_eq!(setup.copies(), [] as [PathBuf; 0]);
}

#[tokio::test]
async fn another_worktree_of_the_user_counts_too() {
    let setup = Setup::new().await;
    let wish = setup.wish();
    let git = |words: &[&str]| setup.world.git_in("repo", words);
    git(&["worktree", "add", "--quiet", "--detach", "../other tree"]);
    git(&["checkout", "--quiet", "HEAD~1"]);

    let found = setup.open(wish).await;
    let path = setup.world.path("other tree").join(PATH);
    assert_eq!(
        (found.path.as_str(), found.copy),
        (path.to_str().expect("text"), None)
    );
}

#[tokio::test]
async fn at_another_commit_a_copy_opens_and_says_why() {
    let setup = Setup::new().await;
    let wish = setup.wish();
    setup
        .world
        .git_in("repo", &["checkout", "--quiet", "HEAD~1"]);

    let why = setup.why_copied(wish.clone()).await;
    assert_eq!(why, "your folder of shop/pay is at another commit.");
    let asked = setup.site.asked.lock().expect("lock").clone();
    assert_eq!(asked, [(wish.head.0, PATH.to_string())]);
}

/// Only the user can read it, and nobody writes into it by mistake.
#[tokio::test]
async fn a_copy_is_private_and_read_only() {
    let setup = Setup::new().await;
    let mut wish = setup.wish();
    wish.head = Sha("4b1d90c7e2a35f6808d1c9b7e3f2a6d5c4b3a291".into());
    let found = setup.open(wish).await;

    let file = PathBuf::from(&found.path);
    let mode = |path: &Path| fs::metadata(path).expect("there").permissions().mode() & 0o777;
    assert_eq!(mode(&file), 0o400);
    assert_eq!(mode(file.parent().expect("folder")), 0o700);
    assert!(file.ends_with("tax.rs"), "the editor knows the language");
    assert_eq!(found.line, 2);
}

#[tokio::test]
async fn own_changes_move_the_line_or_lead_to_a_copy() {
    let setup = Setup::new().await;
    let file = format!("repo/{PATH}");
    setup
        .world
        .write(&file, &format!("// mine\n// mine\n{CODE}"));
    let found = setup.open(setup.wish()).await;
    assert_eq!((found.line, found.copy), (4, None));

    setup.world.write(&file, "fn tax() {}\n");
    let changed = "the file in your folder of shop/pay was changed there.";
    assert_eq!(setup.why_copied(setup.wish()).await, changed);
    fs::remove_file(setup.world.path(&file)).expect("delete");
    assert_eq!(setup.why_copied(setup.wish()).await, changed);

    // A bracket is everywhere.
    setup.world.write(&file, &format!("// mine\n{CODE}"));
    let bracket = FileWish {
        line: 3,
        text: Some("}".into()),
        ..setup.wish()
    };
    assert_eq!(setup.why_copied(bracket).await, changed);
}

/// Then nobody knows which of them it was.
#[tokio::test]
async fn a_changed_line_is_not_taken_for_another_one_that_reads_the_same() {
    let setup = Setup::new().await;
    let twice = "fn a() {\n    return Ok(());\n}\nfn b() {\n    return Ok(());\n}\n";
    setup.commit(twice);
    let wish = FileWish {
        text: Some("    return Ok(());".into()),
        ..setup.wish()
    };
    assert_eq!(setup.open(wish.clone()).await.line, 2);

    let file = format!("repo/{PATH}");
    let changed = twice.replacen("return Ok(());", "todo!();", 1);
    setup.world.write(&file, &format!("{changed}{twice}"));
    let found = in_folder(&setup.world.path("repo"), &wish);
    assert_eq!(found, Err(NotTheirs::OtherLine));
}

/// The changes from GitHub have none of these ends.
#[tokio::test]
async fn lines_with_other_ends_are_the_same() {
    let setup = Setup::new().await;
    setup.commit(&CODE.replace('\n', "\r\n"));
    let changes = "@@ -1,3 +1,3 @@\n fn tax() {\r\n+    let tax = net * rate;\r\n }\r";
    let hunks = patch(changes).expect("a patch");
    let wish = FileWish {
        text: Some(hunks[0].lines[1].text.clone()),
        ..setup.wish()
    };
    let found = setup.open(wish).await;
    assert_eq!((found.line, found.copy), (2, None));
}

/// Git doesn't name the folder with the files then.
#[tokio::test]
async fn a_folder_whose_git_folder_is_elsewhere_counts_too() {
    let setup = Setup::new().await;
    let git = |folder: &str, words: &[&str]| setup.world.git_in(folder, words);
    fs::create_dir(setup.world.path("around")).expect("folder");
    git("around", &["init", "--quiet"]);
    let add = ["submodule", "--quiet", "add", "../repo", "inner"];
    let words = [&["-c", "protocol.file.allow=always"][..], &add].concat();
    git("around", &words);
    let split = ["init", "--quiet", "--separate-git-dir", "../elsewhere.git"];
    git("repo", &split);

    for folder in ["around/inner", "repo"] {
        let found = setup.files_of(folder).of_user(&setup.wish()).await;
        let path = setup.world.path(folder).join(PATH);
        let path = path.to_str().expect("text").to_string();
        assert_eq!(found.map(|found| found.path), Ok(path), "{folder}");
    }
}

/// Git lists it until somebody tells it.
#[tokio::test]
async fn a_worktree_that_is_gone_does_not_count() {
    let setup = Setup::new().await;
    let wish = setup.wish();
    let git = |words: &[&str]| setup.world.git_in("repo", words);
    git(&["worktree", "add", "--quiet", "--detach", "../other"]);
    git(&["checkout", "--quiet", "HEAD~1"]);
    fs::remove_dir_all(setup.world.path("other")).expect("delete");

    let why = setup.why_copied(wish).await;
    assert_eq!(why, "your folder of shop/pay is at another commit.");
}

/// Reading a pipe would wait for whoever writes into it.
#[tokio::test]
async fn only_a_usual_file_is_read() {
    let setup = Setup::new().await;
    let file = setup.world.path("repo").join(PATH);
    fs::remove_file(&file).expect("delete");
    let made = Command::new("mkfifo").arg(&file).status().expect("mkfifo");
    assert!(made.success());
    let both = File::options().read(true).write(true).open(&file);
    let mut pipe = both.expect("the pipe");
    pipe.write_all(CODE.as_bytes()).expect("write");
    // Without the check, the text above would come.
    let end = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        drop(pipe);
    });
    let found = in_folder(&setup.world.path("repo"), &setup.wish());
    end.join().expect("the end");
    assert_eq!(found, Err(NotTheirs::OtherLine));
}

/// The commit is the same, so then it isn't the file that the user sees.
#[tokio::test]
async fn a_copy_without_the_line_is_not_opened() {
    let setup = Setup::with(Ok(b"fn tax() {\n    steal();\n}\n".to_vec())).await;
    let mut wish = setup.wish();
    wish.head = Sha("f00d".into());
    let opened = setup.engine.open_file(wish.clone()).await;
    assert_eq!(opened, Err(OTHER_TEXT.into()));
    assert_eq!(setup.copies(), [] as [PathBuf; 0]);

    // GitHub shows other encodings in its own way.
    let latin = Setup::with(Ok(b"// \xe9\n    let t\xe9 = 1;\n".to_vec())).await;
    assert!(latin.open(wish).await.copy.is_some());
}

/// The pull request can have made the link.
#[tokio::test]
async fn a_link_out_of_the_folder_is_not_followed() {
    let setup = Setup::new().await;
    setup.world.write("secret", CODE);
    let file = setup.world.path("repo").join(PATH);
    fs::remove_file(&file).expect("delete");
    symlink(setup.world.path("secret"), &file).expect("link");

    let why = setup.why_copied(setup.wish()).await;
    assert!(why.contains("was changed there"), "{why}");
}

#[tokio::test]
async fn a_path_that_leads_elsewhere_is_refused() {
    let setup = Setup::new().await;
    let odd = [
        "",
        "../secret",
        "/etc/passwd",
        "src/../../secret",
        ".git/config",
        "a/.GIT/config",
        "a\0b",
    ];
    for path in odd {
        let wish = FileWish {
            path: path.into(),
            ..setup.wish()
        };
        assert_eq!(
            setup.engine.open_file(wish).await,
            Err(ODD_PATH.into()),
            "{path}"
        );
    }
    assert_eq!(*setup.site.asked.lock().expect("lock"), []);
}

#[tokio::test]
async fn what_an_editor_can_not_show_is_refused() {
    let offline = PortError::Offline;
    for (file, why) in [
        (Ok(b"\x7fELF\0".to_vec()), NO_TEXT.to_string()),
        (Err(offline.clone()), offline.to_string()),
    ] {
        let setup = Setup::with(file).await;
        let mut wish = setup.wish();
        wish.head = Sha("f00d".into());
        assert_eq!(setup.engine.open_file(wish).await, Err(why));
        assert_eq!(setup.copies(), [] as [PathBuf; 0]);
    }
}

/// Without lines, nothing else tells that it is no code.
#[tokio::test]
async fn an_own_file_that_is_no_text_is_not_opened_either() {
    let setup = Setup::with(Ok(b"\0".to_vec())).await;
    let wish = FileWish {
        line: 1,
        text: None,
        ..setup.wish()
    };
    let file = setup.world.path("repo").join(PATH);
    assert_eq!(setup.open(wish.clone()).await.copy, None);

    fs::write(&file, b"\x7fELF\0").expect("write");
    let opened = setup.engine.open_file(wish.clone()).await;
    assert_eq!(opened, Err(NO_TEXT.into()));
    let large = vec![b'a'; usize::try_from(LARGEST).expect("a size") + 1];
    fs::write(&file, large).expect("write");
    assert_eq!(setup.engine.open_file(wish).await, Err(NO_TEXT.into()));
}

#[tokio::test]
async fn a_repo_without_a_folder_or_with_a_broken_one_leads_to_a_copy() {
    let setup = Setup::new().await;
    let mut wish = setup.wish();
    wish.pr.repo = "shop/web".into();
    let why = setup.why_copied(wish).await;
    assert_eq!(why, "your settings have no folder for shop/web.");

    let wish = setup.wish();
    fs::remove_dir_all(setup.world.path("repo/.git")).expect("delete");
    let why = setup.why_copied(wish).await;
    assert_eq!(why, "your folder of shop/pay can't be read right now.");
}

#[test]
fn the_reason_shows_no_hidden_signs() {
    let text = NotTheirs::OtherCommit.text("shop/\u{202e}pay");
    assert_eq!(text, "your folder of shop/pay is at another commit");
}

fn grow_old(copy: &FoundFile) {
    let folder = Path::new(&copy.path).parent().expect("a folder");
    let old = SystemTime::now() - 2 * COPY_AGE;
    let folder = File::open(folder).expect("open");
    folder.set_modified(old).expect("another time");
}

/// Also if nobody opens another file and the engine runs for weeks.
#[tokio::test]
async fn old_copies_go_while_the_engine_runs() {
    let setup = Setup::new().await;
    let mut wish = setup.wish();
    wish.head = Sha("f00d".into());
    let copy = setup.open(wish).await;
    // Git needs the real time, and nothing below does.
    tokio::time::pause();
    let files = setup.engine.code_files().expect("files");
    tokio::spawn(async move { files.keep_removing_old_copies().await });
    sleep(2 * CLEAN_EVERY).await;
    assert_eq!(setup.copies().len(), 1, "it is new");

    grow_old(&copy);
    sleep(2 * CLEAN_EVERY).await;
    assert_eq!(setup.copies(), [] as [PathBuf; 0]);
}

#[tokio::test]
async fn all_copies_go_with_the_login_at_github() {
    let setup = Setup::new().await;
    let mut wish = setup.wish();
    wish.head = Sha("f00d".into());
    setup.open(wish).await;
    setup.engine.logged_out(Service::Jira);
    assert_eq!(setup.copies().len(), 1);

    setup.engine.logged_out(Service::Github);
    let gone = async {
        while !setup.copies().is_empty() {
            sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(Duration::from_secs(20), gone).await.expect("gone");
}

#[test]
fn only_old_copies_of_ours_are_deleted() {
    let folder = TempDir::new().expect("temp dir");
    let copies = folder.path().join(COPIES);
    let name = |start: &str| format!("{start}-{}", Uuid::new_v4());
    let old = write_copy(&copies, &name("f00d"), Path::new(PATH), THERE).expect("copy");
    let mine = copies.join("my-notes");
    fs::create_dir(&mine).expect("folder");

    remove_old(&copies, COPY_AGE).expect("deleted");
    assert!(old.exists(), "it can still be open");
    remove_old(&copies, Duration::ZERO).expect("deleted");
    assert!(!old.exists() && mine.exists());
}
