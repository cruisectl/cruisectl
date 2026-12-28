//! A merge of the main branch that waits, and how the user ends it.

use super::*;
use crate::domain::half_merge::{
    ForgottenMerge, LateInMerge, MergeAt, MergeEnd, MergeEnded, MergeMark, MergeStage, OpenInMerge,
    UndoneMerge, WaitingMerge,
};
use crate::domain::put_aside::FirstOf;
use crate::engine::hosting::HalfMerges;
use crate::engine::hosting::folders::half_merge::{NONE_WAITS, mark, not_undone, open_in};
use crate::engine::hosting::folders::put_aside::NO_STORE;
use crate::git::{
    Agreed, Commit, GitError, MarkedFile, Missing, MissingChange, MissingLines, Refused, StillOpen,
    Tree,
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
        taken_back: None,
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
    async fn waiting(&self) -> Option<WaitingMerge> {
        self.folders.waiting(&at()).await.expect("a look")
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
    let path = site.folder().await.display().to_string();
    let expected = WaitingMerge {
        path,
        stage: MergeStage::InConflict,
        files: names(&[TOTAL]),
    };
    assert_eq!(site.waiting().await, Some(expected.clone()));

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
        ..expected
    };
    assert_eq!(site.waiting().await, Some(unchecked));
}

#[tokio::test]
async fn without_a_merge_there_is_nothing_to_show_or_to_end() {
    let site = Site::new().await;
    let no_store = Err(question(NO_STORE));
    assert_eq!(site.folders.waiting(&at()).await, no_store);
    site.make().await;

    assert_eq!(site.waiting().await, None);
    for how in [MergeEnd::Undo, MergeEnd::Forget(None)] {
        let ended = site.folders.end(&at(), &how).await;
        assert_eq!(ended, Err(question(NONE_WAITS)));
    }
    let gone = site.folder().await;
    fs::rename(&gone, site.world.path("elsewhere")).expect("move");
    let looked = site.folders.waiting(&at()).await;
    let why = "The work folder is gone. It was moved or deleted";
    assert_eq!(looked, Err(question(why)));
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
    let kept = undone.kept.clone().expect("it was kept");
    let expected = UndoneMerge {
        path: folder.display().to_string(),
        to: head,
        kept: Some(kept.clone()),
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
    assert_eq!(site.waiting().await, None);
}

#[tokio::test]
async fn a_merge_is_only_forgotten_after_a_yes_to_all_that_is_open() {
    let (site, _) = in_conflict().await;
    let (open, first) = site.asks(None).await;
    assert_eq!(open.marks, names(&[TOTAL]));
    let files: Vec<_> = open
        .lacking
        .first
        .iter()
        .map(|lost| &*lost.file.name)
        .collect();
    assert_eq!(
        files,
        [TOTAL, TOTAL],
        "in the work folder and on the branch"
    );
    site.write(TOTAL, "ours\n").await;

    let (open, second) = site.asks(Some(first.clone())).await;

    assert_eq!(open.marks, names(&[]));
    let [lost] = &open.lacking.first[..] else {
        panic!("one file: {open:?}");
    };
    assert_eq!((&*lost.file.name, lost.what), (TOTAL, LostWhat::Lines));
    assert_eq!(lost.places[0].missing, ["theirs"]);
    // Something that is no part of the merge counts too: the next commit takes it.
    site.write("new.rs", "new\n").await;
    let (same, third) = site.asks(Some(second.clone())).await;
    assert_eq!(same, open);
    assert!(first != second && second != third);
    assert!(site.waiting().await.is_some());
    let forgotten = MergeEnded::Forgotten(ForgottenMerge {
        path: site.folder().await.display().to_string(),
        late: nothing_late(),
    });
    assert_eq!(site.end(MergeEnd::Forget(Some(third))).await, forgotten);
    assert_eq!(site.waiting().await, None);
    assert_eq!(site.read(TOTAL).await, "ours\n");
    assert_eq!(site.read("new.rs").await, "new\n");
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

        assert_eq!(late.taken_back, Some(head));
    }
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

fn still_open(marks: Vec<MarkedFile>, lacking: Vec<MissingChange>) -> StillOpen {
    let id = |letter: &str| letter.repeat(40);
    StillOpen {
        marks,
        lacking,
        tip: Commit::parse(&id("a")).expect("an ID"),
        tree: Tree::parse(&id("b")).expect("an ID"),
    }
}

#[test]
fn a_yes_counts_for_nothing_that_is_open_in_another_way() {
    let id = |letter: &str| letter.repeat(40);
    let first = || still_open(vec![marked("a.rs", "1")], vec![lacks("b.rs", "tax", 1)]);
    let others = [
        still_open(vec![marked("c.rs", "1")], first().lacking),
        still_open(vec![marked("a.rs", "2")], first().lacking),
        still_open(first().marks, vec![lacks("b.rs", "total", 1)]),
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
    let marks = ["a\u{202e}.rs", "a\u{202e}.rs", "b.rs"].map(|path| marked(path, path));
    let hidden = lacks("c\u{202e}.rs", "tax\u{e0041}", 150);
    let open = still_open(marks.into(), vec![hidden, lacks("d.rs", "total", 150)]);

    let shown = open_in(&open);

    assert_eq!(shown.marks, names(&["a.rs", "b.rs"]));
    assert_eq!(shown.lacking.total, 2);
    let [first, second] = &shown.lacking.first[..] else {
        panic!("two files: {shown:?}");
    };
    assert_eq!((&*first.file.name, &*second.file.name), ("c.rs", "d.rs"));
    assert_eq!(first.places[0].missing[0], "tax<U+E0041>");
    assert_eq!(second.places[0].missing.len(), 50);
    assert_eq!(second.more, 100);
}
