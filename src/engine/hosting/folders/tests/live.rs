//! The work folder of a story while its agent works in a terminal.

use super::*;
use crate::agent::AgentPlace;
use crate::engine::hosting::folders::Beside;
use crate::engine::hosting::folders::live::{
    Found, LiveFolders, LiveStart, MERGE, NotOpen, Opening, open_work_of_user,
};
use crate::engine::hosting::folders::since_main::SinceMain;
use crate::git::{AgentGit, LostCommit};

fn anew() -> LiveStart {
    LiveStart::New { fresh: None }
}

fn afresh(why: &str) -> LiveStart {
    LiveStart::New {
        fresh: Some(why.into()),
    }
}

impl Site {
    pub(super) async fn open(&self) -> Opening {
        let opening = LiveFolders::open(&self.folders, &place(), &anew()).await;
        opening.expect("opens")
    }

    /// After the user has agreed to this.
    async fn open_afresh(&self, why: &str) -> Opening {
        let opening = LiveFolders::open(&self.folders, &place(), &afresh(why)).await;
        opening.expect("opens")
    }

    /// The commit that is checked out in the work folder, as Git of the user sees it.
    fn head(&self, place: &AgentPlace) -> Sha {
        Sha(self.world.commit_of(&place.folder, "HEAD").to_string())
    }

    fn user_git(&self, place: &AgentPlace, words: &[&str]) -> String {
        self.world.git_in(&place.folder, words)
    }

    async fn since_main(&self) -> Option<String> {
        let told = self.folders.since_main("shop/pay", BRANCH).await;
        told.expect("a look")
    }

    /// What Git of the user knows in the work folder, also what is on no branch, and its files.
    fn all_in(&self, folder: &Path) -> [String; 4] {
        [
            self.world.git_in(folder, &["rev-parse", "HEAD"]),
            self.world.git_in(folder, &["reflog", "--format=%H"]),
            self.world.git_in(folder, &["stash", "list"]),
            self.world
                .git_in(folder, &["status", "--porcelain", "--ignored"]),
        ]
    }

    /// What is in the trash of the repo.
    fn in_trash(&self) -> Vec<PathBuf> {
        let entries = fs::read_dir(self.world.path("works/trash/shop/pay"));
        let entries = entries.into_iter().flatten().flatten();
        entries
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect()
    }

    /// A question to the remote gets no answer from now on, not even a no.
    fn github_hangs(&self) {
        let head = self.world.path("remote/HEAD");
        fs::remove_file(&head).expect("remove");
        let made = Command::new("mkfifo").arg(&head).status();
        assert!(made.expect("mkfifo").success());
    }

    async fn remarks(&self) -> Vec<String> {
        let look = self.folders.look(&place()).await.expect("a look");
        assert!(look.commit.is_some(), "{look:?}");
        look.remarks
    }
}

/// What the sandbox of the agent shows.
pub(super) fn git_of(place: &AgentPlace) -> AgentGit {
    AgentGit {
        folder: place.folder.clone(),
        git: place.git.clone(),
        reads: place.reads.clone(),
        submodules: place.covered.clone(),
        left_behind: crate::git::LeftBehind::default(),
    }
}

#[tokio::test]
async fn the_user_can_see_beforehand_which_address_the_commits_will_carry() {
    let site = Site::new().await;
    let who = async || site.folders.who_commits("shop/pay", BRANCH).await;
    assert_eq!(who().await, Ok("Robin <robin@example.com>".into()));
    let work = ["config", "user.email", "robin@work.example"];
    site.world.git_in("repo", &work);
    assert_eq!(who().await, Ok("Robin <robin@work.example>".into()));

    // The user can have set another one just for this story.
    site.folders.make(&place()).await.expect("a folder");
    assert_eq!(who().await, Ok("Robin <robin@work.example>".into()));
    let story = ["config", "user.email", "robin@story.example"];
    site.world.git_in(site.folder().await, &story);
    assert_eq!(who().await, Ok("Robin <robin@story.example>".into()));
    let other = site.folders.who_commits("shop/pay", "feat/other").await;
    assert_eq!(other, Ok("Robin <robin@work.example>".into()));

    site.world.git_in("repo", &["config", "user.name", ""]);
    let why = who().await.expect_err("nobody").why;
    assert!(why.starts_with("Git doesn't know who you are."), "{why}");
}

/// The last folder could be in there, with an address of its own.
#[tokio::test]
async fn nobody_is_named_if_the_trash_can_not_be_read() {
    let site = Site::new().await;
    let trash = site.world.path("works/trash/shop/pay");
    fs::create_dir_all(trash.parent().expect("parent")).expect("create");
    let who = async || site.folders.who_commits("shop/pay", BRANCH).await;
    let before = who().await;
    assert!(before.is_ok(), "{before:?}");

    fs::write(&trash, "no folder").expect("write");

    let failure = who().await.expect_err("an unreadable trash");
    assert!(failure.why.contains("trash/shop/pay"), "{}", failure.why);
}

/// What is in the form has to be what everybody will see, whoever makes the folder anew.
#[tokio::test]
async fn an_address_for_one_story_is_still_the_one_after_the_start() {
    for (way, is_live, main_moves) in [
        ("in a terminal", true, true),
        ("by itself", false, true),
        ("by itself, with the same main", false, false),
    ] {
        let site = Site::new().await;
        site.make().await;
        let story = ["config", "user.email", "robin@story.example"];
        site.world.git_in(site.folder().await, &story);
        if main_moves {
            site.main_moves("other.rs", "other\n");
        }
        let who = async || site.folders.who_commits("shop/pay", BRANCH).await;
        let expected = Ok("Robin <robin@story.example>".into());
        assert_eq!(who().await, expected, "{way}");
        let made = async || {
            if is_live {
                // Without a sandbox it fails later, once the folder is there.
                let _ = LiveFolders::open(&site.folders, &place(), &anew()).await;
            } else {
                site.folders.make(&place()).await.expect(way);
            }
        };

        made().await;

        assert_eq!(site.in_trash().len(), 1, "{way}");
        assert_eq!(who().await, expected, "{way}");

        if is_live {
            continue;
        }
        // As after a crash before the new folder is there.
        let folders = site.folders.linked.folders("shop/pay").await.expect(way);
        let folder = folders.find(BRANCH).await.expect(way).expect(way);
        let room = site.folders.make_room(&folders, &folder, &place()).await;
        assert!(room.is_ok(), "{way}");
        assert_eq!(who().await, expected, "{way}, without a folder");
        made().await;
        assert_eq!(who().await, expected, "{way}, again");
    }
}

#[tokio::test]
async fn a_story_without_a_folder_gets_one_with_the_newest_main() {
    let site = Site::with("package_servers = [\"registry.npmjs.org\"]").await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let main = site.main_moves("total.rs", "newer\n");

    let opening = site.open().await;

    assert_eq!(opening.commit, main);
    assert_eq!(opening.notes, Vec::<String>::new());
    assert_eq!(opening.place.folder, site.folder().await);
    assert_eq!(opening.place.network.hosts, ["registry.npmjs.org"]);
    assert_ne!(opening.place.git, opening.place.folder.join(".git"));
    assert!(opening.place.temp.is_dir());
    assert_eq!(site.read("total.rs").await, "newer\n");
    assert_eq!(site.on_github(BRANCH), None, "nothing is pushed");

    site.folders.leave(&opening.place).await;
    assert!(!opening.place.temp.exists());
    assert!(opening.place.folder.exists(), "the work stays");
}

#[tokio::test]
async fn an_agent_in_a_terminal_gets_the_programs_that_the_settings_name() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let tools = site.world.path("home/tools");
    let more = format!("tools = [\"{}\"]", tools.display());
    site.write_settings(settings(&site.world, &more));

    let why = failure(&site).await.why;
    assert!(why.contains("tools is missing"), "{why}");

    fs::create_dir_all(&tools).expect("folder");
    let place = site.open().await.place;
    assert_eq!(place.tools, [tools]);
    let names: Vec<&str> = place.variables.iter().map(|(name, _)| &**name).collect();
    assert_eq!(names, ["CRUISECTL_STORY", "CRUISECTL_PORT"]);
}

/// They would be found out only when the build fails.
#[tokio::test]
async fn the_user_hears_what_a_new_folder_lacks() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.main_moves(".gitattributes", "*.bin filter=lfs\n");
    fs::create_dir_all(site.world.path("repo/libs/tax")).expect("folder");
    let commit = site.world.commit_of("repo", "HEAD");
    let link = format!("160000,{commit},libs/tax");
    site.world
        .git_in("repo", &["update-index", "--add", "--cacheinfo", &link]);
    site.main_moves("logo.bin", "a pointer\n");

    let first = site.open().await;
    // The first agent may not have started, and the second one lacks the same.
    let second = site.open().await;

    let [filters, repos] = &first.notes[..] else {
        panic!("{:?}", first.notes);
    };
    assert!(filters.contains("Git LFS"), "{filters}");
    assert_eq!(
        repos,
        "Other repos inside of this one are empty for the agent: libs/tax."
    );
    assert_eq!(second.notes, first.notes);
}

/// The failure of a start.
async fn failure(site: &Site) -> Failure {
    let refused = LiveFolders::open(&site.folders, &place(), &anew()).await;
    match refused.expect_err("a refusal") {
        NotOpen::Failed(failure) => failure,
        asks @ NotOpen::NeedsFresh { .. } => panic!("{asks:?}"),
    }
}

/// The same for one that the user can do something about.
async fn refused(site: &Site) -> String {
    let failure = failure(site).await;
    assert!(!failure.again, "{failure:?}");
    failure.why
}

/// What the user is asked before an agent gets a fresh Git folder, and what else they can do.
async fn asked(site: &Site, agreed: Option<&str>) -> (String, String) {
    let start = agreed.map_or_else(anew, afresh);
    let refused = LiveFolders::open(&site.folders, &place(), &start).await;
    match refused.expect_err("a question") {
        NotOpen::NeedsFresh { why, instead } => (why, instead),
        failed @ NotOpen::Failed(_) => panic!("{failed:?}"),
    }
}

/// What stands between these words.
fn between<'a>(text: &'a str, before: &str, after: &str) -> &'a str {
    let part = text
        .split_once(before)
        .and_then(|(_, rest)| rest.split_once(after));
    let Some((part, _)) = part else {
        panic!("{text}");
    };
    part
}

/// The agent of before was stopped for it, so the user reads this right after that.
#[tokio::test]
async fn after_another_checkout_the_user_hears_how_an_agent_can_start_again() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    let git = |words: &[&str]| site.user_git(&opening.place, words);
    git(&["checkout", "--quiet", "-b", "another"]);

    let why = refused(&site).await;

    let folder = opening.place.folder.display().to_string();
    assert_eq!(between(&why, "in the work folder ", ". Run"), folder);
    let command = between(&why, "Run \"git ", "\" there");
    git(&command.split(' ').collect::<Vec<_>>());
    site.open().await;
}

/// A session has no work that could be dropped.
#[tokio::test]
async fn without_its_repo_a_session_only_says_to_bring_it_back() {
    let site = Site::new().await;
    site.write_settings(String::new());
    let folders = Beside::new(site.folders);
    let text = "Your settings have no repo shop/pay any more, or its folder is missing. Bring it \
         back";
    let opened = LiveFolders::open(&folders, &place(), &anew()).await;
    let Err(NotOpen::Failed(failure)) = opened else {
        panic!("{opened:?}");
    };
    let whys = [
        Some(failure),
        folders.look(&place()).await.err(),
        folders.take_over(&place()).await.err(),
        folders.branch_at("shop/pay", Path::new("/pay")).await.err(),
    ];
    for failure in whys {
        assert_eq!(failure.expect("a refusal").why, text);
    }
}

/// A file with a secret in it would stay in the history, also if a later commit deletes it.
#[test]
fn the_user_looks_at_the_files_before_all_of_them_are_committed() {
    let (look, rest) = MERGE.split_once("move away").expect("what to do with them");
    assert_eq!(commands_in(look), ["status"]);
    let rest = commands_in(rest);
    assert_eq!(
        rest,
        ["add --all", "commit -m agent", "merge refs/agent/head"]
    );
}

/// Both have commits and files that nobody has committed, and the agent has a new file and a
/// changed one.
pub(super) fn both_work(site: &Site, place: &AgentPlace) {
    let agent = git_of(place);
    site.world.agent_work(&agent, "agent.rs");
    site.world.agent_work(&agent, "total.rs");
    let own = place.folder.join("own.rs");
    fs::write(&own, "own\n").expect("write");
    site.user_git(place, &["add", "own.rs"]);
    site.user_git(place, &["commit", "--quiet", "-m", "own"]);
    fs::write(own, "own and later\n").expect("write");
}

fn commands_in(told: &str) -> Vec<&str> {
    let parts = told.split('"');
    parts.filter_map(|part| part.strip_prefix("git ")).collect()
}

/// Runs the commands of a text as they stand there, and nothing else.
fn do_as_told(site: &Site, place: &AgentPlace, told: &str) {
    let commands = commands_in(told);
    assert_eq!(commands.len(), 4, "{told}");
    assert!(told.contains("If Git finds nothing to commit, go on"));
    for command in commands {
        let has_nothing = site.user_git(place, &["status", "--porcelain"]).is_empty();
        if command.starts_with("commit") && has_nothing {
            continue;
        }
        site.user_git(place, &command.split(' ').collect::<Vec<_>>());
    }
}

#[track_caller]
fn has_all_of_both(site: &Site, place: &AgentPlace) {
    let log = site.user_git(place, &["log", "--format=%s"]);
    for work in ["agent.rs", "total.rs", "own"] {
        assert!(log.lines().any(|line| line == work), "{work}: {log}");
    }
    let files = [
        ("agent.rs", "agent.rs"),
        ("total.rs", "total.rs"),
        ("own.rs", "own and later\n"),
    ];
    for (file, text) in files {
        let now = fs::read_to_string(place.folder.join(file)).expect("a file");
        assert_eq!(now, text, "{file}");
    }
}

#[tokio::test]
async fn after_commits_of_both_the_user_can_merge_them_or_begin_afresh() {
    for wants_them in [true, false] {
        let site = Site::new().await;
        if !has_sandbox(&site.world.git) {
            return;
        }
        let opening = site.open().await;
        both_work(&site, &opening.place);

        let (why, instead) = asked(&site, None).await;

        assert!(why.contains("The branch lacks 2 commits: "), "{why}");
        for title in ["\"agent.rs\"", "\"total.rs\""] {
            assert!(why.contains(title), "{why}");
        }
        let next = if wants_them {
            let folder = opening.place.folder.display().to_string();
            assert_eq!(between(&instead, "go to ", ". Its files"), folder);
            do_as_told(&site, &opening.place, &instead);
            has_all_of_both(&site, &opening.place);
            site.open().await
        } else {
            site.open_afresh(&why).await
        };
        let log = site.user_git(&opening.place, &["log", "--format=%s"]);
        assert_eq!(log.contains("agent.rs"), wants_them);
        assert_eq!(next.notes.is_empty(), wants_them, "{:?}", next.notes);
    }
}

/// Whether their files are still there or not, and whether the agent went on or not.
#[tokio::test]
async fn commits_that_the_user_took_out_only_come_back_if_they_want_them() {
    for (reset, goes_on, wants_them) in [
        ("--hard", false, true),
        ("--mixed", false, true),
        ("--hard", true, true),
        ("--mixed", true, true),
        ("--mixed", false, false),
    ] {
        let site = Site::new().await;
        if !has_sandbox(&site.world.git) {
            return;
        }
        let opening = site.open().await;
        let agent = git_of(&opening.place);
        site.world.agent_work(&agent, "agent.rs");
        site.folders.take_over(&place()).await.expect("takes over");
        let git = |words: &[&str]| site.user_git(&opening.place, words);
        git(&["reset", "--quiet", reset, "HEAD~1"]);
        if goes_on {
            site.world.agent_work(&agent, "later.rs");
        }

        let (why, instead) = asked(&site, None).await;

        let case = format!("{reset} {goes_on} {wants_them}: {why}");
        assert!(why.contains("were taken out of the branch"), "{case}");
        let count = if goes_on { "2 commits: " } else { "1 commit: " };
        assert!(why.contains(count), "{case}");
        let next = if wants_them {
            do_as_told(&site, &opening.place, &instead);
            site.open().await
        } else {
            site.open_afresh(&why).await
        };
        assert_eq!(site.head(&opening.place), next.commit);
        let log = git(&["log", "--format=%s"]);
        assert_eq!(log.contains("agent.rs"), wants_them, "{case}");
        assert_eq!(log.contains("later.rs"), goes_on, "{case}");
        if !wants_them {
            let [note] = &next.notes[..] else {
                panic!("{:?}", next.notes);
            };
            let old = note.strip_suffix('.').and_then(place_of_old);
            git(&["fetch", "--quiet", old.expect("a place"), BRANCH]);
            let title = git(&["log", "-1", "--format=%s", "FETCH_HEAD"]);
            assert_eq!(title, "agent.rs");
        }
    }
}

/// Where a text says that the Git folder of the agent before is.
fn place_of_old(told: &str) -> Option<&str> {
    let (_, place) = told.split_once("All that the agent before had is in ")?;
    Some(place)
}

/// The next start finds nothing any more that it could tell.
#[tokio::test]
async fn a_start_that_fails_after_the_yes_says_where_the_old_git_folder_is() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    site.world.agent_work(&git_of(&opening.place), "agent.rs");
    site.folders.take_over(&place()).await.expect("takes over");
    site.user_git(&opening.place, &["reset", "--quiet", "--hard", "HEAD~1"]);
    let (why, _) = asked(&site, None).await;
    // Where the temporary folders belong.
    let temps = site.folders.temps.root();
    fs::remove_dir_all(temps).expect("delete");
    fs::write(temps, "").expect("write");

    let failed = LiveFolders::open(&site.folders, &place(), &afresh(&why)).await;

    let Err(NotOpen::Failed(failure)) = failed else {
        panic!("{failed:?}");
    };
    let old = place_of_old(&failure.why).expect("a place");
    assert!(Path::new(old).join("HEAD").exists(), "{old}");
}

/// The commits are only in the Git folder of the agent then, which is somewhere else.
#[tokio::test]
async fn without_the_work_folder_the_user_is_asked_too() {
    for moves_it_back in [true, false] {
        let site = Site::new().await;
        if !has_sandbox(&site.world.git) {
            return;
        }
        let opening = site.open().await;
        site.world.agent_work(&git_of(&opening.place), "agent.rs");
        let (folder, away) = (&opening.place.folder, site.world.path("away"));
        fs::rename(folder, &away).expect("move");

        let (why, instead) = asked(&site, None).await;

        assert!(why.contains("was moved or deleted"), "{why}");
        assert!(why.contains("The remote lacks 1 commit: "), "{why}");
        assert!(why.contains("\"agent.rs\""), "{why}");
        assert_eq!(asked(&site, Some("Another one.")).await.0, why);
        assert!(!folder.exists());
        if moves_it_back {
            let to = instead.split_once("move it back to ").expect("a place").1;
            fs::rename(&away, to.trim_end_matches('.')).expect("move");
            site.open().await;
            let log = site.user_git(&opening.place, &["log", "--format=%s"]);
            assert!(log.contains("agent.rs"), "{log}");
        } else {
            let next = site.open_afresh(&why).await;
            let mut notes = next.notes.iter();
            let old = notes.find_map(|note| place_of_old(note)).expect("a note");
            assert!(Path::new(old.trim_end_matches('.')).join("HEAD").exists());
            assert_eq!(site.head(&next.place), next.commit);
        }
    }
}

/// Such as a branch of its own.
#[tokio::test]
async fn other_work_of_an_agent_goes_out_of_the_way_after_a_yes() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    let agent = git_of(&opening.place);
    let ask = |words: &[&str]| site.world.agent_git(&agent, words);
    ask(&["checkout", "--quiet", "-b", "spare"]);
    site.world.agent_work(&agent, "spare.rs");
    ask(&["checkout", "--quiet", BRANCH]);

    let (why, _) = asked(&site, None).await;

    assert!(why.contains("\"spare.rs\""), "{why}");
    // More than the user has seen.
    ask(&["checkout", "--quiet", "spare"]);
    site.world.agent_work(&agent, "later.rs");
    ask(&["checkout", "--quiet", BRANCH]);
    let (now, _) = asked(&site, Some(&why)).await;
    assert!(now.contains("\"later.rs\""), "{now}");
    site.open_afresh(&now).await;
}

/// Nothing else could ever start there.
#[tokio::test]
async fn what_git_can_not_read_goes_out_of_the_way_too() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    let agent = git_of(&opening.place);
    let pipe = "rm .git/packed-refs; mkfifo .git/packed-refs";
    assert!(site.world.agent_runs(&agent, pipe));

    let (why, _) = asked(&site, None).await;

    assert!(why.contains("Git can't read "), "{why}");
    site.open_afresh(&why).await;
}

/// It would be too big the next time as well.
#[tokio::test]
async fn what_is_too_big_goes_out_of_the_way_too() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    let agent = git_of(&opening.place);
    let commit = "(echo title; echo; yes more | head -c 6000000) > .git/text \
        && git commit --quiet --allow-empty --cleanup=verbatim -F .git/text";
    assert!(site.world.agent_runs(&agent, commit));

    let (why, _) = asked(&site, None).await;

    assert!(why.contains("more than 5 MB"), "{why}");
    site.open_afresh(&why).await;
}

#[test]
fn the_question_names_what_the_branch_lacks() {
    let commit = |number: usize, title: &str| LostCommit {
        id: Commit::parse(&format!("{number}").repeat(40)).expect("an ID"),
        title: title.into(),
        date: None,
        is_amended: false,
    };
    let ask = |found: Found, commits| found.in_words("/work", "feat/a", commits);
    let long = "x".repeat(100);
    let four = [
        commit(1, "One\u{1b}[31m \u{202e}"),
        commit(2, &long),
        commit(3, "Three"),
        commit(4, "Four"),
    ];

    let (why, instead) = ask(Found::TakenOut, Some(&four));
    let all = format!(
        "The agent before still has commits that were taken out of the branch feat/a. The branch \
         lacks 4 commits: 11111111 \"One[31m \", 22222222 \"{}…\", 33333333 \"Three\", 1 more.",
        "x".repeat(60)
    );
    assert_eq!(why, all);
    assert_eq!(
        instead,
        format!("If you want them back, go to /work. {MERGE}")
    );
    let folder = "/home/sam/.local/share/cruisectl/default/work/shop/billing-api/\
         feat~PAY-155-cache-customer-lookup";
    let (_, instead) = Found::TakenOut.in_words(folder, "feat/a", None);
    // The tests of the form look whether a small window has room for it.
    let of_form = include_str!("../../../../../tests/ui/texts/taken_out.txt");
    assert_eq!(instead, of_form.trim_end());

    let (why, instead) = ask(Found::NoWorkFolder, Some(&four[2..3]));
    assert!(why.ends_with("The remote lacks 1 commit: 33333333 \"Three\"."));
    assert!(instead.ends_with("move it back to /work."), "{instead}");
    let (why, _) = ask(Found::NoWorkFolder, None);
    assert!(why.ends_with("which commits the remote lacks."), "{why}");

    let (why, instead) = ask(Found::Both, Some(&four[2..3]));
    assert!(
        why.ends_with("lacks 1 commit: 33333333 \"Three\"."),
        "{why}"
    );
    assert!(instead.contains(MERGE), "{instead}");

    let (why, instead) = ask(Found::Other, None);
    assert!(why.ends_with("Nobody can tell which commits the branch lacks."));
    assert_eq!(instead, "");
    let (why, _) = ask(Found::Unusable("It is \u{202e}too big.".into()), Some(&[]));
    assert!(why.ends_with("It is too big."), "{why}");
    let (_, instead) = ask(Found::Submodules("libs/tax".into()), Some(&[]));
    assert!(instead.contains(MERGE), "{instead}");
}

/// The end of a test that would wait for a remote without an answer.
async fn soon<T>(wait: impl Future<Output = T>) -> T {
    let done = tokio::time::timeout(Duration::from_secs(20), wait).await;
    done.expect("it waits for GitHub")
}

/// All that the form shows of it in a small window.
const BEGINS_AGAIN: &str =
    "This branch has nothing of its own, so it begins again with the newest main. ";

fn short_waits() -> RemoteWaits {
    let short = Duration::from_millis(300);
    RemoteWaits {
        start: short,
        form: short,
        stop: short,
    }
}

fn lacks(commits: &str, folder: &Path) -> String {
    format!(
        "The branch {BRANCH} lacks {commits} of main. To get them, stop the agent. Then run \"git \
         fetch\" and \"git merge origin/main\" in {}.",
        folder.display()
    )
}

/// The first agent never ran, for example because it had no login.
#[tokio::test]
async fn a_branch_without_any_work_begins_again_with_the_newest_main() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let first = site.open().await;
    assert_eq!(site.since_main().await, None, "it has all of main");
    let main = site.main_moves("other.rs", "other\n");
    let told = site.since_main().await.expect("a word");
    assert!(told.starts_with(BEGINS_AGAIN), "{told}");
    let folder = first.place.folder.display().to_string();
    assert!(told.contains(&folder), "{told}");

    let second = site.open().await;

    assert_ne!(first.commit, main);
    assert_eq!(second.commit, main);
    assert_eq!(second.notes.len(), 1, "{:?}", second.notes);
    assert_eq!(site.read("other.rs").await, "other\n");
    assert_eq!(site.since_main().await, None);
}

/// The same for one that no agent was ever in.
#[tokio::test]
async fn a_folder_without_an_agent_begins_again_too() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let first = site.make().await;
    let main = site.main_moves("other.rs", "other\n");

    let opening = site.open().await;

    assert_ne!(first, main);
    assert_eq!(opening.commit, main);
    let trash = site.in_trash();
    let [old] = &trash[..] else {
        panic!("{trash:?}");
    };
    let told = format!(
        "The branch {BRANCH} had nothing of its own, so it began again. Its old work folder is in \
         {} for at least two weeks, and :saved lists it.",
        old.display()
    );
    assert_eq!(opening.notes, [told]);
}

#[tokio::test]
async fn a_folder_that_has_all_of_main_is_not_made_anew() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let first = site.make().await;

    let opening = site.open().await;

    assert_eq!((opening.commit, opening.notes), (first, Vec::new()));
    assert_eq!(site.in_trash(), Vec::<PathBuf>::new());
}

/// The next start finds nothing any more that it could tell.
#[tokio::test]
async fn a_start_that_fails_after_the_old_folder_went_away_says_where_it_is() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.make().await;
    site.main_moves("other.rs", "other\n");
    // The temporary folder for the agent is the last thing that it gets.
    fs::write(site.world.path("works/agent-temp"), "").expect("write");

    let failure = failure(&site).await;

    let trash = site.in_trash();
    let [old] = &trash[..] else {
        panic!("{trash:?}");
    };
    let told = format!(
        "Its old work folder is in {} for at least two weeks, and :saved lists it",
        old.display()
    );
    assert!(failure.why.ends_with(&told), "{failure:?}");
}

fn write(folder: &Path, name: &str) {
    fs::write(folder.join(name), "mine\n").expect("write");
}

fn commit_in(world: &World, folder: &Path) {
    write(folder, "half.rs");
    world.git_in(folder, &["add", "."]);
    world.git_in(folder, &["commit", "--quiet", "-m", "mine"]);
}

#[tokio::test]
async fn a_folder_with_anything_of_its_own_stays_and_the_user_hears_that_main_has_moved_on() {
    type Work = fn(&World, &Path);
    // With the reason, if the form can't see it before.
    let works: [(&str, &str, Work); 6] = [
        ("a new file", "", |_, folder| write(folder, "half.rs")),
        ("a changed file", "", |_, folder| write(folder, "total.rs")),
        ("an ignored file", "files that Git ignores", |_, folder| {
            write(folder, "keys.local");
        }),
        ("a commit", "", commit_in),
        (
            "a lost commit",
            "commits that no branch has",
            |world, folder| {
                commit_in(world, folder);
                world.git_in(folder, &["reset", "--quiet", "--hard", "HEAD~"]);
            },
        ),
        (
            "a stash",
            "commits that are not at the remote",
            |world, folder| {
                write(folder, "total.rs");
                world.git_in(folder, &["stash", "--quiet"]);
            },
        ),
    ];
    for (what, why, work) in works {
        let site = Site::new().await;
        if !has_sandbox(&site.world.git) {
            return;
        }
        site.main_moves(".gitignore", "*.local\n");
        site.make().await;
        let folder = site.folder().await;
        work(&site.world, &folder);
        let before = site.all_in(&folder);
        site.main_moves("other.rs", "other\n");
        site.main_moves("other.rs", "another\n");

        let opening = site.open().await;

        let [told] = &opening.notes[..] else {
            panic!("{what}: {:?}", opening.notes);
        };
        let stays = told.strip_prefix(&lacks("2 newer commits", &folder));
        let stays = stays.unwrap_or_else(|| panic!("{what}: {told}"));
        assert_eq!(stays.is_empty(), why.is_empty(), "{what}: {told}");
        assert!(stays.contains(why), "{what}: {told}");
        assert_eq!(site.in_trash(), Vec::<PathBuf>::new(), "{what}");
        assert_eq!(opening.place.folder, folder, "{what}");
        assert_eq!(site.all_in(&folder), before, "{what}");
        assert!(!folder.join("other.rs").exists(), "{what}");
    }
}

/// Another program can still have it open.
#[tokio::test]
async fn a_folder_that_is_in_use_stays() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let first = site.make().await;
    site.main_moves("other.rs", "other\n");
    let mut sleep = Command::new("sleep");
    let sleep = sleep.arg("100").current_dir(site.folder().await);
    let _shell = Ended(sleep.spawn().expect("a program"));

    let opening = site.open().await;

    let told = format!(
        "{} It didn't begin again with the newest commit: A terminal or another program is open in \
         the work folder.",
        lacks("1 newer commit", &opening.place.folder)
    );
    assert_eq!((opening.commit, opening.notes), (first, vec![told]));
}

/// Others can have it by now, so it isn't made anew.
#[tokio::test]
async fn a_branch_that_was_pushed_stays_and_the_form_says_how_to_get_what_it_lacks() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let first = site.make().await;
    let folder = site.folder().await;
    site.world
        .git_in(&folder, &["push", "--quiet", "origin", BRANCH]);
    let main = site.main_moves("other.rs", "other\n");

    let told = site.since_main().await.expect("a word");

    let lacks = format!("The branch {BRANCH} lacks 1 newer commit of main.");
    assert!(told.starts_with(&lacks), "{told}");
    for command in told.split('"').skip(1).step_by(2) {
        let words: Vec<&str> = command.split(' ').skip(1).collect();
        site.world.git_in(&folder, &words);
    }
    assert_eq!(site.since_main().await, None);
    let opening = site.open().await;
    assert_ne!(first, main);
    assert_eq!((opening.commit, opening.notes), (main, Vec::new()));
}

#[tokio::test]
async fn an_agent_that_goes_on_finds_its_folder_as_it_was() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let first = site.make().await;
    site.main_moves("other.rs", "other\n");

    let again = LiveFolders::open(&site.folders, &place(), &LiveStart::GoesOn).await;

    let again = again.expect("opens");
    assert_eq!((again.commit, again.notes), (first, Vec::new()));
}

#[tokio::test]
async fn without_an_answer_of_github_the_agent_starts_and_the_user_hears_what_nobody_knows() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    assert_eq!(site.since_main().await, None, "there is no branch yet");
    let first = site.make().await;
    fs::rename(site.world.path("remote"), site.world.path("away")).expect("rename");

    let told = site.since_main().await;
    let opening = site.open().await;

    let unknown =
        format!("Nobody could find out whether main has moved on since the branch {BRANCH} began.");
    assert_eq!(told, Some(unknown.clone()));
    assert_eq!((opening.commit, opening.notes), (first, vec![unknown]));
}

/// What was heard earlier still counts, but nothing goes away for it.
#[tokio::test]
async fn without_an_answer_of_github_the_folder_stays_and_the_user_hears_what_it_lacks_at_least() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let first = site.make().await;
    site.main_moves("other.rs", "other\n");
    let told = site.since_main().await.expect("a word");
    assert!(told.contains("begins again"), "{told}");
    fs::rename(site.world.path("remote"), site.world.path("away")).expect("rename");

    let told = site.since_main().await.expect("a word");
    let opening = site.open().await;

    let least = format!("The branch {BRANCH} lacks at least 1 newer commit of main.");
    assert!(told.starts_with(&least), "{told}");
    let least = lacks("at least 1 newer commit", &opening.place.folder);
    assert_eq!((opening.commit, opening.notes), (first, vec![least]));
    assert_eq!(site.in_trash(), Vec::<PathBuf>::new());
}

#[tokio::test]
async fn a_github_that_never_answers_holds_up_neither_the_form_nor_the_start() {
    let mut site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let first = site.make().await;
    site.main_moves("other.rs", "other\n");
    site.since_main().await.expect("a word");
    site.folders.waits = short_waits();
    site.github_hangs();

    let told = soon(site.since_main()).await.expect("a word");
    assert!(told.contains("lacks at least 1 newer commit"), "{told}");

    // A new engine doesn't even know the name of the main branch yet.
    let mut anew = folders(&site.world, &site.settings);
    anew.waits = short_waits();
    let told = soon(anew.since_main("shop/pay", BRANCH)).await;
    let told = told.expect("a look").expect("a word");
    assert!(told.starts_with("Nobody could find out"), "{told}");

    assert_eq!(soon(site.open()).await.commit, first);
}

#[tokio::test]
async fn a_github_that_never_answers_does_not_hold_up_a_stop() {
    let mut site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    write(&opening.place.folder, "half.rs");
    site.folders.waits = short_waits();
    site.github_hangs();

    let open = soon(LiveFolders::open_work(&site.folders, &place())).await;

    assert_eq!(open.expect("a look").files, 1);
}

/// Merged with a commit of its own, and deleted on GitHub.
#[tokio::test]
async fn nobody_says_that_a_merged_branch_never_had_any_work() {
    let site = Site::new().await;
    let base = site.make().await;
    site.write("new.rs", "new\n").await;
    let commit = site.commit(&base).await;
    let pushed = site.folders.push(&place(), &commit).await;
    pushed.expect("push");
    let git = |words: &[&str]| site.world.git_in("repo", words);
    git(&["fetch", "--quiet", "origin", BRANCH]);
    git(&["merge", "--quiet", "--no-ff", "-m", "merge", "FETCH_HEAD"]);
    git(&["push", "--quiet", "origin", "main"]);
    site.world.git_in("remote", &["branch", "-D", BRANCH]);

    let told = site.since_main().await.expect("a word");

    assert!(told.starts_with(BEGINS_AGAIN), "{told}");
}

#[test]
fn names_of_branches_are_safe_in_what_the_user_hears() {
    for lacks in [None, Some(2)] {
        let since = SinceMain {
            lacks,
            is_asked: true,
        };
        let told = since.in_words(["a\u{202e}b", "c\u{202e}d"], "Run", Path::new("/work"));
        let told = told.expect("a word");
        assert!(told.contains("ab") && told.contains("cd"), "{told}");
        assert!(!told.contains('\u{202e}'), "{told:?}");
    }
}

/// Also files that nobody has committed: the user sees them there and goes on with them.
#[tokio::test]
async fn an_agent_goes_on_in_the_folder_that_is_there() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let first = site.open().await;
    fs::write(first.place.folder.join("half.rs"), "half\n").expect("write");
    site.main_moves("other.rs", "other\n");

    let second = site.open().await;

    assert_eq!(second.place.folder, first.place.folder);
    assert_eq!(second.commit, first.commit);
    assert_eq!(site.read("half.rs").await, "half\n");
}

#[tokio::test]
async fn a_branch_that_is_on_github_is_gone_on_with_and_the_user_hears_it() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.world
        .git_in("repo", &["checkout", "--quiet", "-b", BRANCH]);
    site.world.write("repo/early.rs", "early\n");
    site.world.git_in("repo", &["add", "."]);
    site.world
        .git_in("repo", &["commit", "--quiet", "-m", "early"]);
    site.world
        .git_in("repo", &["push", "--quiet", "origin", BRANCH]);
    site.world.git_in("repo", &["checkout", "--quiet", "main"]);
    site.world
        .git_in("repo", &["branch", "--quiet", "-D", BRANCH]);

    let opening = site.open().await;

    assert_eq!(Some(&opening.commit), site.on_github(BRANCH).as_ref());
    assert_eq!(site.read("early.rs").await, "early\n");
    let told = format!("The branch {BRANCH} was on GitHub already, so the agent goes on with it.");
    assert_eq!(opening.notes, [told]);
}

#[tokio::test]
async fn no_agent_starts_beside_a_program_that_still_runs_there() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    let program = in_sandbox(&opening.place.folder);

    let failure = failure(&site).await;
    assert!(failure.again, "{failure:?}");
    assert!(failure.why.contains("still runs"), "{failure:?}");
    let failure = site.folders.take_over(&place()).await;
    assert!(failure.expect_err("not yet").again);

    drop(program);
    site.open().await;
}

#[tokio::test]
async fn a_look_sees_what_is_checked_out() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    let commit = async || site.folders.look(&place()).await.expect("a look").commit;
    assert_eq!(commit().await, Some(opening.commit.clone()));

    // The agent has a Git folder of its own.
    let agent = git_of(&opening.place);
    site.world.agent_work(&agent, "agent.rs");
    assert_eq!(commit().await, Some(opening.commit.clone()));

    let git = |words: &[&str]| site.user_git(&opening.place, words);
    git(&["commit", "--quiet", "--allow-empty", "-m", "own"]);
    let own = site.head(&opening.place);
    assert_ne!(own, opening.commit);
    assert_eq!(commit().await, Some(own));

    git(&["checkout", "--quiet", "-b", "another"]);
    assert_eq!(commit().await, None);
}

/// Git of the user would obey the settings in there.
#[tokio::test]
async fn a_look_warns_of_other_repos_in_the_folder() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    assert_eq!(site.remarks().await, Vec::<String>::new());

    let deep: PathBuf = std::iter::repeat_n("d", 210).collect();
    fs::create_dir_all(opening.place.folder.join(deep)).expect("folders");
    let remarks = site.remarks().await;
    let [remark] = &remarks[..] else {
        panic!("{remarks:?}");
    };
    assert!(
        remark.starts_with("Nobody could look into d/d/"),
        "{remark}"
    );
    fs::remove_dir_all(opening.place.folder.join("d")).expect("remove");

    let git = git_of(&opening.place);
    for name in ["a", "b", "c", "d"] {
        site.world
            .agent_git(&git, &["init", "--quiet", &format!("libs/{name}\u{1b}")]);
    }

    let remarks = site.remarks().await;
    let [remark] = &remarks[..] else {
        panic!("{remarks:?}");
    };
    assert!(
        remark.contains("libs/a, libs/b, libs/c, 1 more"),
        "{remark}"
    );
    assert!(remark.contains("Don't use Git inside of them"), "{remark}");
}

#[tokio::test]
async fn the_commits_of_an_agent_get_onto_the_branch_after_its_end() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    assert_eq!(site.folders.take_over(&place()).await, Ok(None));
    let agent = git_of(&opening.place);
    let commit = Sha(site.world.agent_work(&agent, "agent.rs").to_string());

    let told = site.folders.take_over(&place()).await;

    let text = format!("Its commits are on the branch {BRANCH}.");
    assert_eq!(told, Ok(Some(text)));
    assert_eq!(site.head(&opening.place), commit);
    assert_eq!(site.on_github(BRANCH), None, "nothing is pushed");
    assert_eq!(
        site.folders.take_over(&place()).await,
        Ok(None),
        "only once"
    );
}

/// The Git data of cruisectl doesn't hear of that by itself.
#[tokio::test]
async fn commits_that_the_user_pushed_from_the_folder_are_not_open_work() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let place = site.open().await.place;
    site.world.agent_work(&git_of(&place), "one.rs");
    let open = async || {
        let open = LiveFolders::open_work(&site.folders, &self::place()).await;
        open.expect("a look").commits
    };
    let took_over = site.folders.take_over(&self::place()).await;
    assert!(took_over.expect("a word").is_some());
    assert_eq!(open().await, 1);

    site.user_git(&place, &["push", "--quiet", "origin", BRANCH]);
    assert_eq!(open().await, 0);

    // Without an answer, what is known counts.
    site.world.agent_work(&git_of(&place), "two.rs");
    fs::rename(site.world.path("remote"), site.world.path("away")).expect("rename");
    assert_eq!(open().await, 1);
}

/// GitHub may have deleted it after a merge that left something out.
#[tokio::test]
async fn commits_of_a_branch_that_is_gone_on_github_are_open_work_again() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let place = site.open().await.place;
    site.world.agent_work(&git_of(&place), "one.rs");
    let took_over = site.folders.take_over(&self::place()).await;
    took_over.expect("takes over");
    site.user_git(&place, &["push", "--quiet", "origin", BRANCH]);
    let open = async || {
        let open = LiveFolders::open_work(&site.folders, &self::place()).await;
        open.expect("a look").commits
    };
    assert_eq!(open().await, 0);

    site.world.git_in("remote", &["branch", "-D", BRANCH]);

    assert_eq!(open().await, 1);
}

/// Git of the user pushes them, and that asks nobody.
#[tokio::test]
async fn copied_files_in_the_commits_of_an_agent_are_named() {
    let site = Site::with("copy_files = [\"values.log\"]").await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.main_moves(".gitignore", "*.log\n");
    site.world.write("repo/values.log", "VALUE=made up 4711\n");
    let opening = site.open().await;
    let stop = CancellationToken::new();
    let prepared = FolderHands::prepare(&site.folders, &place(), &[], stop).await;
    prepared.expect("a folder").how.expect("fine");
    let agent = git_of(&opening.place);
    let git = |words: &[&str]| site.world.agent_git(&agent, words);
    git(&["add", "--force", "values.log"]);
    git(&["commit", "--quiet", "-m", "all of it"]);

    let told = site.folders.take_over(&place()).await;

    let told = told.expect("takes over").expect("news");
    assert!(told.starts_with("Its commits are on the branch"), "{told}");
    assert!(told.contains("(values.log)"), "{told}");
}

/// Nothing else stops them once the user merges with their own Git.
#[tokio::test]
async fn the_user_hears_of_copied_files_before_they_merge_by_hand() {
    let site = Site::with("copy_files = [\"values.log\"]").await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    site.main_moves(".gitignore", "*.log\n");
    site.world.write("repo/values.log", "VALUE=made up 4711\n");
    let opening = site.open().await;
    let stop = CancellationToken::new();
    let readied = FolderHands::prepare(&site.folders, &place(), &[], stop).await;
    readied.expect("a folder").how.expect("fine");
    let agent = git_of(&opening.place);
    let git = |words: &[&str]| site.world.agent_git(&agent, words);
    git(&["add", "--force", "values.log"]);
    git(&["commit", "--quiet", "-m", "all of it"]);
    fs::write(opening.place.folder.join("own.rs"), "own\n").expect("write");
    site.user_git(&opening.place, &["add", "own.rs"]);
    site.user_git(&opening.place, &["commit", "--quiet", "-m", "own"]);
    let comes_first = |text: &str| {
        let warning = text.find("Don't merge them yet").expect("a warning");
        let merge = text.find("git merge").expect("the way");
        assert!(warning < merge && text.contains("(values.log)"), "{text}");
    };

    let told = site.folders.take_over(&place()).await;
    comes_first(&told.expect("a look").expect("words"));

    // The question at the next start names the same way.
    let next = LiveFolders::open(&site.folders, &place(), &anew()).await;
    let Err(NotOpen::NeedsFresh { instead, .. }) = next else {
        panic!("{next:?}");
    };
    comes_first(&instead);
}

/// The words tell what really helps.
#[tokio::test]
async fn commits_of_both_are_kept_and_the_user_can_merge_them() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    both_work(&site, &opening.place);
    let own = site.head(&opening.place);

    let told = site.folders.take_over(&place()).await.expect("a look");

    let told = told.expect("words");
    assert!(
        told.contains("You and the agent both made commits"),
        "{told}"
    );
    assert_eq!(site.head(&opening.place), own, "nothing is replaced");
    do_as_told(&site, &opening.place, &told);
    has_all_of_both(&site, &opening.place);
}

/// The next agent gets its own Git folder, but nothing of the last one is lost.
#[tokio::test]
async fn work_that_never_got_onto_the_branch_is_named_at_the_next_start() {
    let site = Site::new().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let opening = site.open().await;
    let agent = git_of(&opening.place);
    let ask = |words: &[&str]| site.world.agent_git(&agent, words);
    ask(&["checkout", "--quiet", "--detach"]);
    site.world.agent_work(&agent, "lost.rs");
    ask(&["checkout", "--quiet", BRANCH]);

    let next = site.open().await;

    let [note] = &next.notes[..] else {
        panic!("{:?}", next.notes);
    };
    let (_, folder) = note.split_once("keeps them in ").expect("a place");
    assert!(Path::new(folder.trim_end_matches('.')).exists(), "{note}");
}

#[tokio::test]
async fn a_work_folder_is_known_by_its_path() {
    let site = Site::new().await;
    site.make().await;
    let folder = site.folder().await;
    let branch = async |path: &Path| site.folders.branch_at("shop/pay", path).await;
    assert_eq!(branch(&folder).await, Ok(Some(BRANCH.into())));
    assert_eq!(branch(&site.world.path("repo")).await, Ok(None));
}

/// On macOS there is none, so these don't need one either.
#[tokio::test]
async fn an_agent_without_a_sandbox_works_with_the_git_of_the_user() {
    let site = Site::new().await;
    let main = site.main_moves("total.rs", "newer\n");

    let opened = site.folders.open_unguarded(&place()).await.expect("opens");

    assert_eq!(opened.folder, site.folder().await);
    assert_eq!(opened.notes, Vec::<String>::new());
    assert!(opened.temp.is_dir());
    let git = |words: &[&str]| site.world.git_in(&opened.folder, words);
    assert_eq!(git(&["rev-parse", "HEAD"]).trim(), main.0);
    assert_eq!(git(&["branch", "--show-current"]).trim(), BRANCH);

    site.folders.leave_unguarded(&opened).await;
    assert!(!opened.temp.exists());
    assert!(opened.folder.exists(), "the work stays");
}

#[tokio::test]
async fn what_an_agent_without_a_sandbox_has_not_saved_is_counted() {
    let site = Site::new().await;
    let opened = site.folders.open_unguarded(&place()).await.expect("opens");
    let folders = site.folders.linked.folders("shop/pay").await;
    let folders = folders.expect("folders");
    let folder = folders.find(BRANCH).await.expect("a look").expect("there");
    let open = async || {
        let open = open_work_of_user(&folders, &folder).await.expect("a look");
        (open.files, open.commits)
    };
    assert_eq!(open().await, (0, 0));

    site.write("one.rs", "one\n").await;
    site.write("two.rs", "two\n").await;
    let git = |words: &[&str]| site.world.git_in(&opened.folder, words);
    git(&["add", "one.rs"]);
    git(&["commit", "--quiet", "-m", "One"]);
    assert_eq!(open().await, (1, 1));

    git(&["push", "--quiet", "origin", BRANCH]);
    folders.store().fetch().await.expect("a fetch");
    assert_eq!(open().await, (1, 0));
}

/// The next agent goes on there, and hears of a branch that somebody has switched to.
#[tokio::test]
async fn no_agent_without_a_sandbox_starts_on_another_branch() {
    let site = Site::new().await;
    let opened = site.folders.open_unguarded(&place()).await.expect("opens");
    site.write("half.rs", "half\n").await;
    let again = site.folders.open_unguarded(&place()).await.expect("opens");
    assert_eq!(again.folder, opened.folder);
    assert_eq!(site.read("half.rs").await, "half\n");

    let git = ["switch", "--quiet", "-c", "other"];
    site.world.git_in(&opened.folder, &git);

    let refused = site.folders.open_unguarded(&place()).await;
    let why = refused.expect_err("another branch").why;
    assert!(
        why.contains("Another branch or commit is checked out"),
        "{why}"
    );
}
