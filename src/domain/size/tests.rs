use super::*;
use crate::domain::{ChangeBody, ChangeKind, FileChange, Sha};

fn file(path: &str, added: u32, removed: u32) -> FileChange {
    FileChange {
        path: path.into(),
        has_odd_path: false,
        old_path: None,
        kind: ChangeKind::Modified,
        added,
        removed,
        // GitHub leaves out the lines of a large file, but still counts them.
        body: ChangeBody::NoPatch,
    }
}

fn changes(files: Vec<FileChange>) -> Changes {
    Changes {
        head: Sha("a1b2c3".into()),
        files,
        is_cut: false,
    }
}

fn known(lines: u32, most: Option<u32>) -> HowBig {
    let size = ChangeSize {
        lines,
        files: 2,
        is_cut: false,
        largest: vec![("src/pay.rs".into(), lines)],
    };
    HowBig::Known { size, most }
}

#[test]
fn what_a_program_wrote_does_not_count() {
    let size = ChangeSize::of(&changes(vec![
        file("src/pay.rs", 30, 12),
        file("Cargo.lock", 900, 700),
        file("web/package-lock.json", 5_000, 0),
        file("web/app.min.js", 1, 1),
        file("tests/snapshots/pay.snap", 80, 80),
        file("web/__snapshots__/pay.js", 80, 80),
        file("tests/pay.rs", 8, 0),
    ]));
    let largest = vec![("src/pay.rs".into(), 42), ("tests/pay.rs".into(), 8)];
    let expected = ChangeSize {
        lines: 50,
        files: 2,
        is_cut: false,
        largest,
    };
    assert_eq!(size, expected);
}

#[test]
fn only_the_largest_files_are_named() {
    let mut files: Vec<_> = (1..=9)
        .map(|at| file(&format!("src/{at}.rs"), at, 0))
        .collect();
    files.push(file("src/moved.rs", 0, 0));
    let size = ChangeSize::of(&changes(files));
    assert_eq!((size.lines, size.files), (45, 10));
    let names: Vec<_> = size.largest.iter().map(|(name, _)| &**name).collect();
    assert_eq!(names, ["src/9.rs", "src/8.rs", "src/7.rs"]);

    let size = ChangeSize::of(&changes(vec![file("src/moved.rs", 0, 0)]));
    assert_eq!(size.largest, [], "nothing to read there");
}

#[test]
fn numbers_that_nobody_can_count_stay_large() {
    let size = ChangeSize::of(&changes(vec![file("a", u32::MAX, 5), file("b", 7, 0)]));
    assert_eq!(size.lines, u32::MAX);
}

#[test]
fn a_change_is_too_big_with_more_lines_than_the_settings_say() {
    for (lines, most, is_too_big) in [(400, 400, false), (401, 400, true), (401, 1_000, false)] {
        let size = known(lines, None).with_most(Some(most));
        assert_eq!(size.is_too_big(), is_too_big, "{lines} of {most}");
        assert_eq!(size.lines().is_empty(), !is_too_big, "{:?}", size.lines());
    }
}

#[test]
fn a_size_that_does_not_matter_is_not_named() {
    for size in [known(9_000, None), HowBig::Unread] {
        let size = size.with_most(Some(0));
        assert_eq!(size, HowBig::Unasked);
        assert_eq!((size.lines(), size.is_too_big()), (vec![], false));
    }
}

#[test]
fn a_big_change_says_where_most_of_it_is() {
    let size = ChangeSize {
        lines: 1_240,
        files: 31,
        is_cut: false,
        largest: vec![("src/a \"\n- b".into(), 700), ("src/c.rs".into(), 1)],
    };
    let lines = HowBig::Known {
        size: size.clone(),
        most: Some(400),
    }
    .lines();
    let expected = [
        "It is a big change: 1240 lines in 31 files, and your settings say 400 at most. \
         The largest files:",
        "- \"src/a ' - b\": 700 lines",
        "- \"src/c.rs\": 1 line",
    ];
    assert_eq!(lines, expected);

    let cut = ChangeSize {
        is_cut: true,
        ..size
    };
    let most = Some(400);
    let lines = HowBig::Known { size: cut, most }.lines();
    let start = "It is a big change: at least 1240 lines in at least 31 files, and";
    assert!(lines[0].starts_with(start), "{lines:?}");
}

/// Never as if it were small.
#[test]
fn what_can_not_be_read_is_said() {
    assert_eq!(
        HowBig::Unread.with_most(Some(400)).lines(),
        ["cruisectl couldn't read how big the change is."]
    );
    assert_eq!(
        known(1, Some(400)).with_most(None).lines(),
        [
            "It changes 1 line in 2 files. cruisectl couldn't read in your settings whether \
             that is too big."
        ]
    );
    let HowBig::Known { size, most } = known(12, Some(400)) else {
        unreachable!()
    };
    let size = ChangeSize {
        is_cut: true,
        ..size
    };
    let cut = HowBig::Known { size, most };
    assert_eq!(
        cut.lines(),
        [
            "GitHub doesn't list all changed files, so the change can be bigger than the \
             12 lines that cruisectl has counted."
        ]
    );
    assert!(!cut.is_too_big());
}
