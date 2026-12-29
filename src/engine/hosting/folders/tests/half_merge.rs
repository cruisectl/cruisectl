//! A merge of the main branch that waits, and how the user ends it.

use super::*;
use crate::domain::half_merge::{
    ForgottenMerge, LateInMerge, MergeAt, MergeEnd, MergeEnded, MergeFolder, MergeMark, MergeStage,
    OpenInMerge, UndoneMerge, WaitingMerge,
};
use crate::domain::put_aside::FirstOf;
use crate::engine::hosting::HalfMerges;
use crate::engine::hosting::folders::half_merge::{NONE_WAITS, mark, not_undone, open_in};
use crate::engine::hosting::folders::put_aside::NO_STORE;
use crate::git::stops::run_until;
use crate::git::{
    Agreed, Commit, GitError, MarkedFile, Missing, MissingChange, MissingLines, Refused, StillOpen,
    Tree, Unsettled,
};

const TOTAL: &str = "total.rs";

fn at() -> MergeAt {
    MergeAt {
        repo: "shop/pay".into(),
        branch: BRANCH.into(),
    }
}

fn names(names: &[&str]) -> FirstOf<String> {
    FirstOf {
        first: names.iter().map(ToString::to_string).collect(),
        total: names.len(),
    }
}

fn nothing_late() -> LateInMerge {
    LateInMerge {
        taken_back: vec![],
        rescued: names(&[]),
    }
}

/// With the conflict as Git has left it, and the commit from before the merge.
async fn in_conflict() -> (Site, Sha) {
    let site = Site::new().await;
    let base = site.make().await;
    site.write(TOTAL, "ours\n").await;
    let head = site.commit(&base).await;
    site.main_moves(TOTAL, "theirs\n");
    let merged = site.folders.merge_main(&place(), &head).await;
    assert!(matches!(merged, Ok(Merged::Conflict { .. })), "{merged:?}");
    (site, head)
}

impl Site {
    async fn look(&self) -> MergeFolder {
        let look = self.folders.look_at_merge(&at()).await.expect("a look");
        look.expect("a folder")
    }

    async fn waiting(&self) -> Option<WaitingMerge> {
        self.look().await.waiting
    }

    async fn end(&self, how: MergeEnd) -> MergeEnded {
        self.folders.end(&at(), &how).await.expect("an end")
    }

    async fn asks(&self, agreed: Option<MergeMark>) -> (OpenInMerge, MergeMark) {
        match self.end(MergeEnd::Forget(agreed)).await {
            MergeEnded::Asks { open, mark } => (open, mark),
            ended => panic!("it should ask: {ended:?}"),
        }
    }

    fn git(&self, folder: &Path, words: &[&str]) -> String {
        self.world.git_in(folder, words)
    }

    async fn note(&self) -> PathBuf {
        let folder = self.folder().await;
        let data = self.git(&folder, &["rev-parse", "--absolute-git-dir"]);
        Path::new(data.trim()).join("cruisectl-merge")
    }
}

#[tokio::test]
async fn a_merge_that_waits_is_named_with_its_files() {
    let (site, _) = in_conflict().await;
    let look = site.look().await;
    assert_eq!(look.path, site.folder().await.display().to_string());
    let nothing = FirstOf {
        first: vec![],
        total: 0,
    };
    assert_eq!(look.kept, Ok(nothing));
    let expected = WaitingMerge {
        stage: MergeStage::InConflict,
        files: names(&[TOTAL]),
        commits: 0,
        in_the_way: None,
    };
    assert_eq!(look.waiting, Some(expected.clone()));

    // As if the computer had stopped while the files were written.
    let note = site.note().await;
    let text = fs::read(&note).expect("a note");
    let rest = text.strip_prefix(b"ready").expect("it waits");
    fs::write(&note, [b"begun", rest].concat()).expect("write");
    let cut_off = WaitingMerge {
        stage: MergeStage::CutOff,
        ..expected.clone()
    };
    assert_eq!(site.waiting().await, Some(cut_off));

    fs::write(&note, text).expect("write");
    let folder = site.folder().await;
    site.git(&folder, &["fetch", "--quiet", "origin", "main"]);
    let merge = ["merge", "--quiet", "-s", "ours", "-m", "by hand"];
    site.git(&folder, &["stash", "--quiet"]);
    site.git(&folder, &[&merge[..], &["FETCH_HEAD"]].concat());
    let unchecked = WaitingMerge {
        stage: MergeStage::Unchecked,
        commits: 1,
        ..expected
    };
    assert_eq!(site.waiting().await, Some(unchecked));
}

#[tokio::test]
async fn without_a_merge_there_is_nothing_to_show_or_to_end() {
    let site = Site::new().await;
    let no_store = Err(question(NO_STORE));
    assert_eq!(site.folders.look_at_merge(&at()).await, no_store);
    site.make().await;

    assert_eq!(site.waiting().await, None);
    for how in [MergeEnd::Undo, MergeEnd::Forget(None)] {
        let ended = site.folders.end(&at(), &how).await;
        assert_eq!(ended, Err(question(NONE_WAITS)));
    }
    let gone = site.folder().await;
    fs::rename(&gone, site.world.path("elsewhere")).expect("move");
    assert_eq!(site.folders.look_at_merge(&at()).await, Ok(None));
    let ended = site.folders.end(&at(), &MergeEnd::Undo).await;
    let why = "The work folder is gone. It was moved or deleted";
    assert_eq!(ended, Err(question(why)));
}

#[tokio::test]
async fn an_undo_says_where_everything_is_that_was_not_committed() {
    let (site, head) = in_conflict().await;
    site.write(TOTAL, "hours of work\n").await;
    site.write("new.rs", "also work\n").await;
    site.write(".env", "X=1\n").await;

    let ended = site.end(MergeEnd::Undo).await;

    let MergeEnded::Undone(undone) = ended else {
        panic!("it should be undone: {ended:?}");
    };
    let folder = site.folder().await;
    let [kept] = &undone.kept[..] else {
        panic!("one commit: {undone:?}");
    };
    let expected = UndoneMerge {
        path: folder.display().to_string(),
        to: head,
        kept: vec![kept.clone()],
        commits: 0,
        is_agent_aside: false,
        left_out: names(&[".env"]),
        late: nothing_late(),
    };
    assert_eq!(undone, expected);
    assert_eq!(site.read(TOTAL).await, "ours\n");
    assert_eq!(site.read(".env").await, "X=1\n");
    let show = |file: &str| site.git(&folder, &["show", &format!("{}:{file}", kept.0)]);
    assert_eq!(show(TOTAL).trim(), "hours of work");
    assert_eq!(show("new.rs").trim(), "also work");
    let named = ["for-each-ref", "--format=%(objectname)", "refs/agent/kept"];
    assert!(site.git(&folder, &named).contains(&kept.0));
    let look = site.look().await;
    assert_eq!(look.waiting, None);
    let listed = look.kept.expect("a list");
    assert_eq!(listed.total, 1);
    assert_eq!(listed.first[0].id, *kept);
    assert_eq!(listed.first[0].title, format!("Open changes in {BRANCH}"));
}

/// Whoever kept it can have chosen any title.
#[tokio::test]
async fn what_was_kept_is_safe_to_show() {
    let site = Site::new().await;
    site.make().await;
    let folder = site.folder().await;
    let title = "\u{202e}work";
    let words = ["commit", "--quiet", "--allow-empty", "-m", title];
    site.git(&folder, &words);
    let commit = site.git(&folder, &["rev-parse", "HEAD"]);
    let name = format!("refs/agent/kept/{}", commit.trim());
    site.git(&folder, &["update-ref", &name, commit.trim()]);

    let kept = site.look().await.kept.expect("a list");

    assert_eq!(kept.first[0].title, "work");
    assert!(kept.first[0].date.is_some());
}

/// The merge can still be seen and ended.
#[tokio::test]
async fn damaged_kept_work_does_not_hide_a_merge_that_waits() {
    let (site, _) = in_conflict().await;
    let place = site.folder().await.join(".git/refs/agent/kept");
    fs::create_dir_all(&place).expect("folder");
    fs::write(place.join("a"), "").expect("write");

    let look = site.look().await;

    assert!(look.waiting.is_some(), "{look:?}");
    let why = look.kept.expect_err("nobody can read it");
    assert!(why.contains("can't be read"), "{why}");
    let ended = site.end(MergeEnd::Undo).await;
    assert!(matches!(ended, MergeEnded::Undone(_)), "{ended:?}");
}

#[tokio::test]
async fn a_folder_that_nobody_can_look_at_is_not_gone() {
    let site = Site::new().await;
    site.make().await;
    let folder = site.folder().await;
    let parent = folder.parent().expect("a parent").to_path_buf();
    fs::rename(&parent, site.world.path("elsewhere")).expect("move");
    std::os::unix::fs::symlink(&parent, &parent).expect("link");

    let looked = site.folders.look_at_merge(&at()).await;

    assert!(looked.is_err(), "{looked:?}");
}

#[tokio::test]
async fn a_merge_is_only_forgotten_after_a_yes_to_all_that_is_open() {
    let (site, _) = in_conflict().await;
    let (open, first) = site.asks(None).await;
    assert_eq!(open.marks, names(&[TOTAL]));
    site.write(TOTAL, "ours\n").await;

    let (open, second) = site.asks(Some(first.clone())).await;

    assert_eq!((open.marks, open.uncommitted), (names(&[]), names(&[])));
    let [lost] = &open.lacking.first[..] else {
        panic!(
            "one file, although the branch lacks it too: {:?}",
            open.lacking
        );
    };
    assert_eq!((&*lost.file.name, lost.what), (TOTAL, LostWhat::Lines));
    assert_eq!(lost.places[0].missing, ["theirs"]);
    // Something that is no part of the merge counts too: the next commit takes it.
    site.write("new.rs", "new\n").await;
    let (same, third) = site.asks(Some(second.clone())).await;
    assert_eq!(same.lacking, open.lacking);
    assert!(first != second && second != third);
    assert!(site.waiting().await.is_some());
    let forgotten = MergeEnded::Forgotten(ForgottenMerge {
        path: site.folder().await.display().to_string(),
        kept: vec![],
        late: nothing_late(),
    });
    assert_eq!(site.end(MergeEnd::Forget(Some(third))).await, forgotten);
    assert_eq!(site.waiting().await, None);
    assert_eq!(site.read(TOTAL).await, "ours\n");
    assert_eq!(site.read("new.rs").await, "new\n");
}

/// The user could overlook a loss between files that only have to be committed.
#[tokio::test]
async fn what_only_has_to_be_committed_does_not_count_as_missing() {
    let (site, _) = in_conflict().await;
    site.write(TOTAL, "ours\ntheirs\n").await;

    let (open, _) = site.asks(None).await;

    let nothing = FirstOf {
        first: vec![],
        total: 0,
    };
    let expected = OpenInMerge {
        marks: names(&[]),
        lacking: nothing,
        uncommitted: names(&[TOTAL]),
    };
    assert_eq!(open, expected);
}

#[tokio::test]
async fn a_merge_that_is_sorted_out_is_forgotten_without_a_question() {
    let (site, _) = in_conflict().await;
    site.write(TOTAL, "ours\ntheirs\n").await;
    let folder = site.folder().await;
    site.git(&folder, &["commit", "--quiet", "--all", "-m", "by hand"]);

    let ended = site.end(MergeEnd::Forget(None)).await;

    assert!(matches!(ended, MergeEnded::Forgotten(_)), "{ended:?}");
    assert_eq!(site.waiting().await, None);
}

#[tokio::test]
async fn a_commit_that_was_taken_from_the_branch_is_named() {
    for how in [MergeEnd::Undo, MergeEnd::Forget(None)] {
        let (site, head) = in_conflict().await;
        let folder = site.folder().await;
        site.write(TOTAL, "ours\ntheirs\n").await;
        site.git(
            &folder,
            &["commit", "--quiet", "--all", "--amend", "-m", "new"],
        );

        let late = match site.end(how).await {
            MergeEnded::Undone(undone) => undone.late,
            MergeEnded::Forgotten(forgotten) => forgotten.late,
            ended @ MergeEnded::Asks { .. } => panic!("{ended:?}"),
        };

        assert_eq!(late.taken_back, [head]);
    }
}

/// An undo that is killed after `is_right` and before its end.
async fn cut_off_undo(
    prepare: impl AsyncFn(&Site),
    is_right: impl Fn(&Site, &Path) -> bool,
) -> (Site, Sha) {
    let (mut early, mut late) = (0_usize, 256);
    while late - early > 1 {
        let after = early.midpoint(late);
        let (site, head) = in_conflict().await;
        prepare(&site).await;
        let (at, undo) = (at(), MergeEnd::Undo);
        let ended = run_until(after, Box::pin(site.folders.end(&at, &undo))).await;
        if ended.is_some() {
            late = after;
        } else if is_right(&site, &site.folder().await) {
            return (site, head);
        } else {
            early = after;
        }
    }
    panic!("no step is in between");
}

fn is_back(_: &Site, folder: &Path) -> bool {
    fs::read_to_string(folder.join(TOTAL)).is_ok_and(|text| text == "ours\n")
}

/// The user has put other words into the commit from before the merge, and has solved the
/// conflict in the files.
async fn solve_after_an_amend(site: &Site) {
    let folder = site.folder().await;
    let amend = ["commit", "--quiet", "--allow-empty", "--amend", "-m", "new"];
    site.git(&folder, &amend);
    site.write(TOTAL, "hours of work\n").await;
}

/// What the first one has kept is no longer in the files when the second one looks.
#[tokio::test]
async fn an_undo_after_one_that_was_cut_off_names_all_that_both_have_kept() {
    let (site, head) = cut_off_undo(solve_after_an_amend, is_back).await;
    site.write("later.rs", "after the crash\n").await;

    let ended = site.end(MergeEnd::Undo).await;

    let MergeEnded::Undone(undone) = ended else {
        panic!("it should be undone: {ended:?}");
    };
    let folder = site.folder().await;
    let [first, second] = &undone.kept[..] else {
        panic!("two commits: {undone:?}");
    };
    let show = |file: String| site.git(&folder, &["show", &file]);
    assert_eq!(show(format!("{}:{TOTAL}", first.0)).trim(), "hours of work");
    let later = show(format!("{}:later.rs", second.0));
    assert_eq!(later.trim(), "after the crash");
    assert_eq!(undone.late.taken_back, [head]);
}

#[tokio::test]
async fn a_merge_that_is_forgotten_after_a_cut_off_undo_names_what_was_kept() {
    let (site, head) = cut_off_undo(solve_after_an_amend, is_back).await;
    let (_, mark) = site.asks(None).await;

    let ended = site.end(MergeEnd::Forget(Some(mark))).await;

    let MergeEnded::Forgotten(forgotten) = ended else {
        panic!("it should be forgotten: {ended:?}");
    };
    let [kept] = &forgotten.kept[..] else {
        panic!("one commit: {forgotten:?}");
    };
    let folder = site.folder().await;
    let work = site.git(&folder, &["show", &format!("{}:{TOTAL}", kept.0)]);
    assert_eq!(work.trim(), "hours of work");
    assert_eq!(forgotten.late.taken_back, [head]);
}

#[tokio::test]
async fn commits_that_a_cut_off_undo_has_taken_from_the_branch_still_count() {
    let feature = async |site: &Site| {
        let folder = site.folder().await;
        site.write("feature.rs", "a feature\n").await;
        site.git(&folder, &["add", "feature.rs"]);
        site.git(&folder, &["commit", "--quiet", "-m", "a feature"]);
    };
    let is_gone = |site: &Site, folder: &Path| {
        site.git(folder, &["log", "-1", "--format=%s"]).trim() != "a feature"
    };
    let (site, head) = cut_off_undo(feature, is_gone).await;

    let look = site.waiting().await.expect("it waits");
    let ended = site.end(MergeEnd::Undo).await;

    assert_eq!((look.stage, look.commits), (MergeStage::CutOff, 1));
    let MergeEnded::Undone(undone) = ended else {
        panic!("it should be undone: {ended:?}");
    };
    assert_eq!((undone.commits, undone.to), (1, head));
}

/// Nobody asks the remote for that name here.
#[tokio::test]
async fn a_newer_default_branch_with_any_name_does_not_stop_an_undo() {
    for name in ["main", "trunk"] {
        let site = Site::new().await;
        let move_on = |file: &str| {
            site.world.write(&format!("repo/{file}"), "theirs\n");
            site.git(Path::new("repo"), &["add", "."]);
            site.git(Path::new("repo"), &["commit", "--quiet", "-m", "newer"]);
            site.git(Path::new("repo"), &["push", "--quiet", "origin", name]);
        };
        for place in ["remote", "repo"] {
            site.git(Path::new(place), &["branch", "-M", "main", name]);
        }
        let base = site.make().await;
        site.write(TOTAL, "ours\n").await;
        let head = site.commit(&base).await;
        move_on(TOTAL);
        let merged = site.folders.merge_main(&place(), &head).await;
        assert!(matches!(merged, Ok(Merged::Conflict { .. })), "{merged:?}");
        move_on("newer.rs");
        let folder = site.folder().await;
        site.git(&folder, &["stash", "--quiet", "--include-untracked"]);
        site.git(&folder, &["fetch", "--quiet", "origin", name]);
        let merge = ["merge", "--quiet", "-s", "ours", "-m", "by hand"];
        site.git(&folder, &[&merge[..], &["FETCH_HEAD"]].concat());

        let look = site.waiting().await.expect("it waits");
        let ended = site.end(MergeEnd::Undo).await;

        assert_eq!(look.commits, 1, "{name}");
        let MergeEnded::Undone(undone) = ended else {
            panic!("it should be undone: {ended:?}");
        };
        assert_eq!((undone.commits, undone.to), (1, head), "{name}");
    }
}

#[tokio::test]
async fn a_note_that_nobody_can_read_says_how_to_go_on() {
    let (site, _) = in_conflict().await;
    let note = site.note().await;
    fs::write(&note, "").expect("write");

    let looked = site.folders.look_at_merge(&at()).await;

    let failure = looked.expect_err("it is broken");
    let start = "Could not read the note about the merge of the main branch, ";
    assert!(failure.why.starts_with(start), "{failure:?}");
    assert!(
        failure
            .why
            .contains("by hand, delete this note, and try again")
    );
    assert!(!failure.again);
    for how in [MergeEnd::Undo, MergeEnd::Forget(None)] {
        assert_eq!(site.folders.end(&at(), &how).await, Err(failure.clone()));
    }
    fs::remove_file(note).expect("delete");
    assert_eq!(site.waiting().await, None);
}

/// The user has to know before they choose how to end it.
#[tokio::test]
async fn a_look_says_what_is_in_the_way_and_what_to_do_about_it() {
    let (site, _) = in_conflict().await;
    let folder = site.folder().await;
    let is_in_the_way = async |expected: &str| {
        let look = site.waiting().await.expect("it waits");
        let why = look.in_the_way.expect("something is in the way");
        assert!(why.contains(expected), "{why}");
        for how in [MergeEnd::Undo, MergeEnd::Forget(None)] {
            let ended = site.folders.end(&at(), &how).await;
            assert_eq!(ended.map_err(|failure| failure.why + "."), Err(why.clone()));
        }
    };

    site.git(&folder, &["checkout", "--quiet", "-b", "other"]);
    is_in_the_way("Check out that branch again first.").await;
    site.git(&folder, &["checkout", "--quiet", BRANCH]);
    site.git(&folder, &["bisect", "start"]);
    is_in_the_way("throw it away with \"git bisect reset\".").await;
    site.git(&folder, &["bisect", "reset"]);

    assert_eq!(site.waiting().await.expect("it waits").in_the_way, None);
}

/// It could still write to the files.
#[tokio::test]
async fn nothing_ends_while_a_program_of_ours_runs_there() {
    let (site, _) = in_conflict().await;
    if !has_sandbox(&site.world.git) {
        return;
    }
    let folder = site.folder().await;
    let _program = in_sandbox(&folder);
    for how in [MergeEnd::Undo, MergeEnd::Forget(None)] {
        let failure = site.folders.end(&at(), &how).await.expect_err("it runs");
        let why = "A program from earlier still runs in the work folder";
        assert!(failure.why.starts_with(why), "{failure:?}");
        assert!(failure.again);
    }
    assert!(site.waiting().await.is_some());
}

/// As the engine asks. There is no work that could be dropped.
#[tokio::test]
async fn nothing_says_that_a_work_could_be_dropped() {
    let (site, _) = in_conflict().await;
    site.write_settings(String::new());
    let folders = Beside::new(site.next());
    let why =
        "Your settings have no repo shop/pay any more, or its folder is missing. Bring it back";

    let looked = folders.look_at_merge(&at()).await;
    let ended = folders.end(&at(), &MergeEnd::Undo).await;

    assert_eq!(looked, Err(question(why)));
    assert_eq!(ended, Err(question(why)));
}

/// The commit isn't on any branch, so whoever removes the folder has to see it.
#[tokio::test]
async fn what_an_undo_has_kept_is_asked_about_before_the_folder_goes() {
    let (site, _) = in_conflict().await;
    site.write(TOTAL, "hours of work\n").await;
    site.end(MergeEnd::Undo).await;
    let folders = site.folders.linked.existing("shop/pay").await;
    let folders = folders.expect("a look").expect("linked");
    let folder = folders.find(BRANCH).await.expect("a look").expect("there");

    let removed = folders.remove(&folder, &Agreed::default(), None).await;

    assert!(removed.is_err(), "{removed:?}");
}

#[test]
fn an_undo_that_was_cut_off_says_that_nothing_is_lost_and_what_to_do() {
    let cut_off = GitError::Refused(Refused::Unfinished(Box::new(GitError::TimedOut)));
    let failure = not_undone(cut_off);
    let end = ". Nothing is lost: what was there is kept or still in the work folder. Undo the \
               merge again";
    assert!(failure.why.ends_with(end), "{failure:?}");
    let pushed = not_undone(GitError::Refused(Refused::Pushed));
    assert!(!pushed.why.contains("Nothing is lost"), "{pushed:?}");
}

fn marked(path: &str, id: &str) -> MarkedFile {
    MarkedFile {
        path: path.into(),
        id: id.into(),
        is_conflict: true,
    }
}

fn lacks(path: &str, line: &str, lines: usize) -> MissingChange {
    let places = vec![MissingLines {
        added: vec![line.into(); lines],
        ..MissingLines::default()
    }];
    MissingChange {
        path: path.into(),
        id: None,
        main: None,
        what: Missing::Lines {
            places,
            more: 0,
            digest: line.into(),
        },
        moved_to: Vec::new(),
    }
}

fn unsettled(marks: Vec<MarkedFile>, lacking: Vec<MissingChange>) -> Unsettled {
    Unsettled { marks, lacking }
}

fn still_open(files: Unsettled, branch: Unsettled) -> StillOpen {
    let id = |letter: &str| letter.repeat(40);
    StillOpen {
        files,
        branch,
        tip: Commit::parse(&id("a")).expect("an ID"),
        tree: Tree::parse(&id("b")).expect("an ID"),
    }
}

#[test]
fn a_yes_counts_for_nothing_that_is_open_in_another_way() {
    let id = |letter: &str| letter.repeat(40);
    let files = || unsettled(vec![marked("a.rs", "1")], vec![lacks("b.rs", "tax", 1)]);
    let first = || still_open(files(), Unsettled::default());
    let others = [
        still_open(Unsettled::default(), files()),
        still_open(files(), files()),
        still_open(
            unsettled(vec![marked("c.rs", "1")], files().lacking),
            Unsettled::default(),
        ),
        still_open(
            unsettled(vec![marked("a.rs", "2")], files().lacking),
            Unsettled::default(),
        ),
        still_open(
            unsettled(files().marks, vec![lacks("b.rs", "total", 1)]),
            Unsettled::default(),
        ),
        StillOpen {
            tip: Commit::parse(&id("c")).expect("an ID"),
            ..first()
        },
        StillOpen {
            tree: Tree::parse(&id("c")).expect("an ID"),
            ..first()
        },
    ];
    assert_eq!(mark(&first()), mark(&first()));
    for other in others {
        assert_ne!(mark(&first()), mark(&other), "{other:?}");
    }
}

/// Git allows letters that nobody sees or that turn a text around.
#[test]
fn what_is_open_is_safe_to_show_and_short() {
    let marks = ["a\u{202e}.rs", "b.rs"].map(|path| marked(path, path));
    let hidden = lacks("c\u{202e}.rs", "tax\u{e0041}", 150);
    let files = unsettled(marks.into(), vec![hidden, lacks("d.rs", "total", 150)]);
    let on_branch = ["b.rs", "d.rs", "e\u{202e}.rs"].map(|path| lacks(path, "tax", 1));
    let branch = unsettled(vec![marked("a\u{202e}.rs", "1")], on_branch.into());

    let shown = open_in(&still_open(files, branch));

    assert_eq!(shown.marks, names(&["a.rs", "b.rs"]));
    assert_eq!(shown.uncommitted, names(&["e.rs"]));
    assert_eq!(shown.lacking.total, 2);
    let [first, second] = &shown.lacking.first[..] else {
        panic!("two files: {shown:?}");
    };
    assert_eq!((&*first.file.name, &*second.file.name), ("c.rs", "d.rs"));
    assert_eq!(first.places[0].missing[0], "tax<U+E0041>");
    assert_eq!(second.places[0].missing.len(), 50);
    assert_eq!(second.more, 100);
}

#[test]
fn more_missing_changes_than_are_shown_still_count() {
    let many: Vec<_> = (0..250)
        .map(|n| lacks(&format!("{n}.rs"), "tax", 1))
        .collect();
    let files = unsettled(vec![], many);

    let shown = open_in(&still_open(files, Unsettled::default()));

    assert_eq!((shown.lacking.first.len(), shown.lacking.total), (200, 250));
}
