use super::*;
use crate::domain::{ChangeBody, ChangeKind, FileChange, Sha};

fn file(path: &str, added: u32, removed: u32) -> FileChange {
    FileChange {
        path: path.into(),
        has_odd_path: false,
        has_odd_old_path: false,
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

fn known(lines: u32, most: Most) -> HowBig {
    let size = ChangeSize {
        lines,
        files: 2,
        is_cut: false,
        largest: vec![("src/pay.rs".into(), lines)],
        generated: Generated::default(),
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
        generated: Generated {
            lines: 6_922,
            files: 5,
        },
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
    let size = ChangeSize::of(&changes(vec![
        file("a.snap", u32::MAX, 5),
        file("b.snap", 7, 0),
    ]));
    assert_eq!(size.generated.lines, u32::MAX);
}

#[test]
fn a_change_is_too_big_with_more_lines_than_the_settings_say() {
    for (lines, most, is_too_big) in [
        (400, Most::Set(400), false),
        (401, Most::Set(400), true),
        (401, Most::Set(1_000), false),
        (400, Most::Usual, false),
        (401, Most::Usual, true),
    ] {
        let size = known(lines, Most::Unread).with_most(most);
        assert_eq!(size.is_too_big(), is_too_big, "{lines} of {most:?}");
        assert_eq!(size.lines().is_empty(), !is_too_big, "{:?}", size.lines());
    }
}

#[test]
fn a_size_that_does_not_matter_is_not_named() {
    for size in [known(9_000, Most::Unread), HowBig::Unread] {
        let size = size.with_most(Most::Set(0));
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
        generated: Generated {
            lines: 7_800,
            files: 3,
        },
    };
    let lines = |size: &ChangeSize, most| {
        let size = size.clone();
        HowBig::Known { size, most }.lines()
    };
    assert_eq!(
        lines(&size, Most::Set(300)),
        [
            "It is a big change: 1240 lines in 31 files. Not counted: 3 generated files with \
             7800 lines. In your settings, most_lines is 300 for this repo. In the Changes tab, \
             :split asks an AI how to split it. The largest files:",
            "- \"src/a ' - b\": 700 lines",
            "- \"src/c.rs\": 1 line",
        ]
    );

    // Nobody finds a number in the settings that they never wrote.
    let usual = &lines(&size, Most::Usual)[0];
    let says = "More than 400 lines count as big. Set most_lines for this repo to change that.";
    assert!(
        usual.contains(says) && !usual.contains("In your"),
        "{usual}"
    );

    let cut = ChangeSize {
        is_cut: true,
        generated: Generated::default(),
        ..size
    };
    let start = "It is a big change: at least 1240 lines in at least 31 files. Not all changed \
                 files could be read. In your settings";
    let cut = &lines(&cut, Most::Set(300))[0];
    assert!(cut.starts_with(start), "{cut}");
}

/// Never as if it were small.
#[test]
fn what_can_not_be_read_is_said() {
    assert_eq!(
        HowBig::Unread.with_most(Most::Set(400)).lines(),
        ["cruisectl couldn't read how big the change is."]
    );
    let unread = "cruisectl couldn't read most_lines in your settings, so more than 400 lines \
                  count as big.";
    let small = known(1, Most::Unread);
    assert!(!small.is_too_big());
    assert_eq!(
        small.lines(),
        [format!("It changes 1 line in 2 files. {unread}")]
    );
    let big = known(401, Most::Unread);
    assert!(big.is_too_big());
    let first = format!(
        "It is a big change: 401 lines in 2 files. {unread} In the Changes tab, :split asks an \
         AI how to split it. The largest files:"
    );
    assert_eq!(big.lines(), [&*first, "- \"src/pay.rs\": 401 lines"]);

    let size = ChangeSize {
        lines: 12,
        files: 2,
        is_cut: true,
        generated: Generated { lines: 1, files: 1 },
        ..ChangeSize::default()
    };
    let most = Most::Set(400);
    let cut = HowBig::Known { size, most };
    assert_eq!(
        cut.lines(),
        [
            "It changes at least 12 lines in at least 2 files. Not all changed files could be \
             read. Not counted: 1 generated file with 1 line."
        ]
    );
    assert!(!cut.is_too_big());
}

#[test]
fn a_long_path_loses_its_start() {
    let forty = "a".repeat(40);
    let long = "é".repeat(41);
    let of_long = format!("…{}", "é".repeat(39));
    let wide = "支".repeat(20);
    let too_wide = "支".repeat(21);
    let of_wide = format!("…{}", "支".repeat(19));
    for (path, shown) in [
        (&*forty, &*forty),
        (&*long, &*of_long),
        (&*wide, &*wide),
        (&*too_wide, &*of_wide),
        (
            "services/billing/src/payments/visa/Card.java",
            "…/billing/src/payments/visa/Card.java",
        ),
    ] {
        assert_eq!(end_of(path), shown);
    }
}
