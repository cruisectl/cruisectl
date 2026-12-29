//! The question about the files that control the checks, as the user gets it.

use super::*;

fn question(files: &[FilePair]) -> Controls {
    weakened_from(files, &used(&[], &[], ""))
        .controls
        .expect("a question")
}

fn texts(file: &ControlFile) -> Vec<(bool, u32, &str)> {
    let lines = file.lines.iter();
    lines
        .map(|line| (line.is_new, line.number, line.parts[0].text.as_str()))
        .collect()
}

#[test]
fn many_files_are_one_question() {
    let files = [
        pair("justfile", "a:\n    b\nc:\n", "a:\n    b || true\nc:\n"),
        pair("src/pay.rs", "", "fn a() {}\n"),
        pair("deny.toml", "a = 1\n", "# b\na = 1\n"),
        created("AGENTS.md", "Do it.\n"),
        deleted("clippy.toml", "a = 1\n"),
        renamed("old/justfile", "docs/just.txt", "a:\n", "a:\n"),
    ];
    let question = question(&files);
    let paths: Vec<_> = question
        .files
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(
        paths,
        ["justfile", "docs/just.txt", "AGENTS.md", "clippy.toml"]
    );
    let [just, moved, agents, clippy] = question.files.as_slice() else {
        panic!()
    };
    assert_eq!(
        texts(just),
        [(false, 2, "    b"), (true, 2, "    b || true")]
    );
    assert_eq!(just.words, [""; 0]);
    assert_eq!(texts(agents), [(true, 1, "Do it.")]);
    assert_eq!(agents.words, ["This file is new."]);
    assert_eq!(texts(clippy), [(false, 1, "a = 1")]);
    assert_eq!(clippy.words, ["This file is gone."]);
    assert_eq!(moved.old_path.as_deref(), Some("old/justfile"));
    assert_eq!(
        moved.words,
        ["This file is in another place, or has another name."]
    );
}

#[test]
fn a_limit_that_falls_is_said() {
    for (path, was, now) in [
        (
            "pyproject.toml",
            "[tool.coverage.report]\nfail_under = 80\n",
            "[tool.coverage.report]\nfail_under = 60\n",
        ),
        (
            "justfile",
            "a:\n    pytest --cov-fail-under=80\n",
            "a:\n    pytest --cov-fail-under=60\n",
        ),
        (
            ".github/workflows/a.yml",
            "run: pytest --cov-fail-under=80\n",
            "run: pytest --cov-fail-under=60\n",
        ),
        (
            "codecov.yml",
            "coverage: {status: {project: {a: {target: 80%}}}}\n",
            "coverage: {status: {project: {a: {target: 60%}}}}\n",
        ),
    ] {
        let question = question(&[pair(path, was, now)]);
        assert_eq!(
            question.files[0].words,
            ["A limit falls from 80 to 60."],
            "{path}"
        );
    }
}

/// Two changes in one file, and the second is the one that matters.
#[test]
fn no_change_hides_behind_another() {
    let long = "x".repeat(5000);
    let was = format!("a: {long}\nb: 1\nc: 2\nd: just check\ne: 3\n");
    let now = format!("a: {long}y\nb: 1\nc: 2\nd: echo just check\ne: 3\n");
    let question = question(&[pair("codecov.yml", &was, &now)]);
    let file = &question.files[0];
    let numbers: Vec<_> = file.lines.iter().map(|line| line.number).collect();
    assert_eq!(numbers, [1, 1, 4, 4]);
    let size = |line: &ChangedLine| -> usize {
        let parts = line.parts.iter();
        parts
            .map(|part| part.skipped + part.text.chars().count())
            .sum()
    };
    assert_eq!(size(&file.lines[0]), 5003);
    assert_eq!(size(&file.lines[1]), 5004);
    assert!(file.lines[1].parts.len() <= 3);
    assert_eq!((file.hidden_old, file.hidden_new), (0, 0));
}

#[test]
fn what_is_not_shown_is_counted() {
    let many: String = (0..500).map(|number| format!("a{number}: 1\n")).collect();
    let files: Vec<_> = (0..100)
        .map(|number| pair(&format!("a{number}/codecov.yml"), "", &many))
        .collect();
    let question = question(&files);
    assert_eq!(question.files.len(), 100);
    let shown: usize = question.files.iter().map(|file| file.lines.len()).sum();
    assert!(shown <= 3000, "{shown}");
    for file in &question.files {
        assert_eq!(file.lines.len() + file.hidden_old + file.hidden_new, 500);
    }
    assert!(!question.files[0].lines.is_empty());
}

/// A line that only moves can matter, such as `exit 0`.
#[test]
fn a_moved_line_is_shown() {
    let question = question(&[pair("ci/a.sh", "a\nb\nc\nexit 0\n", "exit 0\na\nb\nc\n")]);
    assert_eq!(
        texts(&question.files[0]),
        [(true, 1, "exit 0"), (false, 4, "exit 0")]
    );
}

#[test]
fn text_from_a_file_never_speaks_for_us() {
    let line = "a = 1 # \u{202e}\u{7}\u{200b}\tThis file is fine.";
    let question = question(&[pair("ci/a.sh", "", line)]);
    let file = &question.files[0];
    assert_eq!(
        file.lines[0].parts[0].text,
        "a = 1 # \\u{202e}\\u{7}\\u{200b}    This file is fine."
    );
    assert_eq!(file.words, [""; 0]);
}

#[test]
fn another_change_is_another_question() {
    let id = |files: &[FilePair]| question(files).id;
    let one = pair("ci/a", "a\n", "b\n");
    let first = id(std::slice::from_ref(&one));
    assert_eq!(id(std::slice::from_ref(&one)), first);
    let others = [
        vec![pair("ci/b", "a\n", "b\n")],
        vec![pair("ci/a", "a\n", "c\n")],
        vec![pair("ci/a", "a\nc\n", "b\nc\n")],
        vec![created("ci/a", "b\n")],
        vec![renamed("ci/c", "ci/a", "a\n", "b\n")],
        vec![one.clone(), pair("ci/b", "a\n", "b\n")],
        vec![FilePair {
            now: Some(Text::TooLarge("b\n".into())),
            ..one.clone()
        }],
        vec![FilePair {
            now: Some(Text::NotText("b\n".into())),
            ..one.clone()
        }],
    ];
    let mut ids: Vec<_> = others.iter().map(|files| id(files)).collect();
    ids.push(first);
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 9);
}

/// Shapes that make a small file large, deep or slow to compare.
#[test]
fn hostile_files_end_soon() {
    let mut bomb = "a0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_string();
    for i in 1..30 {
        let aliases = vec![format!("*a{}", i - 1); 10].join(", ");
        bomb.extend([format!("a{i}: &a{i} [{aliases}]\n")]);
    }
    let cases = [
        ("codecov.yml", bomb),
        ("codecov.yml", "[".repeat(100_000)),
        ("codecov.yml", "- ".repeat(100_000)),
        ("tsconfig.json", "{\"a\":".repeat(100_000)),
        ("deny.toml", format!("a = {}", "[".repeat(100_000))),
        ("deny.toml", "a.b.c = 1\n".repeat(25_000)),
        ("justfile", "a\nb\n".repeat(60_000)),
        ("justfile", "\"<<".repeat(80_000)),
        ("Cargo.toml", " ".repeat(1 << 21)),
    ];
    for (path, now) in cases {
        let file = &question(&[pair(path, "b\na\n", &now)]).files[0];
        assert!(
            file.lines.len() + file.hidden_old + file.hidden_new > 0 || !file.words.is_empty(),
            "{path}"
        );
    }
}

/// Each key, folder and pattern may be looked at only a few times.
#[test]
fn hostile_texts_of_the_base_end_soon() {
    let mut texts = vec![
        (0..60_000)
            .map(|i| format!("a{i}: b\n"))
            .collect::<String>(),
        (0..30_000).map(|i| format!("- uses: ./a{i}\n")).collect(),
        "a/".repeat(100_000),
        "*/".repeat(400) + "*",
        "**/a*".repeat(100),
    ];
    // Variables without an end, and those that follow each other.
    let shapes = ["$", "${", "${{", "{{", "$(", "%", "%a", "a/$x", "\\\n"];
    texts.extend(shapes.map(|shape| shape.repeat(1_000_000 / shape.len())));
    let files: Vec<FilePair> = (0..2_000)
        .map(|i| pair(&format!("src/a/a/b{i}.py"), "a\n", "b\n"))
        .collect();
    for text in texts {
        let judged = weakened_from(&files, &used(&files, &[("ci/a.yml", &text)], ""));
        assert_eq!(judged.controls, None, "{}", &text[..20]);
    }
}

/// Only up to this size it is compared, so that it never takes long.
#[test]
fn a_large_file_asks_without_a_comparison() {
    let small = "# a\n".repeat(60_000);
    let large = "# a\n".repeat(70_000);
    assert!(small.len() < 1 << 18 && large.len() > 1 << 18);
    let is_harmless = |was: &str, now: &str| {
        let files = [pair("deny.toml", was, now)];
        weakened_from(&files, &used(&[], &[], ""))
            .controls
            .is_none()
    };
    assert!(is_harmless("# b\n", &small));
    for (was, now) in [("# b\n", &*large), (&*large, "# b\n")] {
        let file = &question(&[pair("deny.toml", was, now)]).files[0];
        assert!(file.words[0].contains("256 KB"), "{}", file.words[0]);
        assert_eq!(file.lines, []);
        assert_eq!((file.hidden_old, file.hidden_new), (0, 0));
    }
}

/// One more file doesn't hide what the others say.
#[test]
fn many_files_are_compared_until_it_takes_too_long() {
    let text = "# a\n".repeat(60_000);
    let mut files = vec![pair("clippy.toml", "a = 1\n", "a = 2\n")];
    files.extend((0..30).map(|i| pair(&format!("a{i}/deny.toml"), "", &text)));
    let files = question(&files).files;
    assert_eq!(files[0].lines.len(), 2);
    let last = files.last().expect("a file that is too much");
    assert!(last.words[0].contains("together"), "{}", last.words[0]);
}

/// Nobody may take a file for harmless because there was too much to read.
#[test]
fn what_is_too_much_to_follow_asks() {
    let many: String = (0..3000).map(|i| format!("a/{i}*\n")).collect();
    let files = [pair("src/b.py", "a\n", "b\n")];
    let judged = weakened_from(&files, &used(&files, &[("ci/a.sh", &many)], ""));
    let words = &judged.controls.expect("a question").files[0].words;
    assert!(words[0].contains("too many files"), "{}", words[0]);
}

/// Whoever writes the line decides how long it is, so nothing of it may be left out unseen.
#[test]
fn a_long_line_is_shown_whole() {
    let fill = "echo a; ".repeat(200);
    let line = |first: &str, last: &str| format!("a: {first}; {fill}{last}; {fill}\n");
    let was = line("just test", "just lint");
    let now = line("true", "true");
    let file = &question(&[pair("ci/a.yml", &was, &now)]).files[0];
    let texts: Vec<_> = texts(file).into_iter().map(|(.., text)| text).collect();
    assert_eq!(
        texts,
        [was.trim_end_matches('\n'), now.trim_end_matches('\n')]
    );
    assert!(file.is_whole());
}

#[test]
fn a_file_says_whether_all_of_it_is_shown() {
    let is_whole =
        |was: &str, now: &str| question(&[pair("ci/a.yml", was, now)]).files[0].is_whole();
    let line = |end: char| format!("a: {}{end}\n", "x".repeat(60_000));
    assert!(is_whole("a: b\n", "a: c\n"));
    assert!(!is_whole(&line('1'), &line('2')), "a part of a line");
    assert!(!is_whole("", &"b: c\n".repeat(1_100)), "some lines");
    assert!(
        !is_whole("a: b\n", &"b: c\n".repeat(60_000)),
        "a large file"
    );
}

#[test]
fn the_end_of_a_long_line_is_shown() {
    let long = "x".repeat(40_000);
    let was = format!("a: just check\nb: {long}1{long}\n");
    let now = format!(
        "a: just check{}|| true\nb: {long}2{long}\n",
        " ".repeat(40_000)
    );
    let question = question(&[pair("ci/a.yml", &was, &now)]);
    let [_, _, hidden, other] = question.files[0].lines.as_slice() else {
        panic!("{:?}", question.files[0].lines)
    };
    let texts = |line: &ChangedLine| -> Vec<(usize, String)> {
        let parts = line.parts.iter();
        parts
            .map(|part| (part.skipped, part.text.clone()))
            .collect()
    };
    assert!(
        texts(hidden)
            .last()
            .is_some_and(|(skipped, text)| *skipped > 0 && text.ends_with("|| true"))
    );
    assert!(texts(other)[1].1.contains('2'), "{:?}", texts(other));
}

/// Otherwise it looks as if the file had it twice.
#[test]
fn a_new_line_is_not_repeated_above_what_belongs_to_it() {
    let was = "class A:\n    def add():\n        a\n";
    let shown = |was: &str, now: &str| -> Vec<(Option<String>, String)> {
        let question = question(&[pair("ci/a.py", was, now)]);
        let text = |parts: &[LinePart]| parts[0].text.clone();
        let lines = question.files[0].lines.iter();
        lines
            .map(|line| (line.below.as_deref().map(text), text(&line.parts)))
            .collect()
    };
    let none = |text: &str| (None, text.to_string());
    let below = |above: &str, text: &str| (Some(above.to_string()), text.to_string());
    let more = format!("{was}\n\ndef halve(n):\n    if n:\n        b\n");
    let whole = ["", "", "def halve(n):", "    if n:", "        b"].map(none);
    assert_eq!(shown(was, &more), whole);
    assert_eq!(shown(&more, was), whole);
    // What didn't change is still named.
    let inside = format!("{was}    def halve(n):\n        b\n");
    let lines = [below("class A:", "    def halve(n):"), none("        b")];
    assert_eq!(shown(was, &inside), lines);
    // Also if something between the two is as before.
    let far = |header: &str, last: &str| format!("class A:\n{header}        x = 1\n{last}");
    let was = far("    def add(a):\n", "        y = 2\n");
    let now = far("    def add(a, b):\n", "        y = 5\n");
    let [old, new] = [("a", 2), ("a, b", 5)].map(|(names, y)| {
        let header = format!("    def add({names}):");
        [
            below("class A:", &header),
            none(&format!("        y = {y}")),
        ]
    });
    let mut lines = shown(&was, &now);
    lines.sort_by_key(|(_, text)| text.contains("b)") || text.contains('5'));
    assert_eq!(lines, [old, new].concat());
    let sections = question(&[pair(
        "ci/a.toml",
        "[a]\nx = 1\ny = 2\n",
        "[b]\nx = 1\ny = 3\n",
    )]);
    let lines = &sections.files[0].lines;
    assert_eq!(lines.len(), 4);
    assert!(lines.iter().all(|line| line.below.is_none()), "{lines:?}");
}

#[test]
fn a_line_says_what_it_belongs_to() {
    for (path, was, now, below) in [
        (
            "codecov.yml",
            "comment:\n  layout: a\n",
            "comment:\n  layout: b\n",
            "comment:",
        ),
        (
            "deny.toml",
            "[bans]\na = 1\nb = 1\n",
            "[bans]\na = 1\nb = 2\n",
            "[bans]",
        ),
        (
            "conftest.py",
            "def a():\n    b()\n",
            "def a():\n    c()\n",
            "def a():",
        ),
    ] {
        let question = question(&[pair(path, was, now)]);
        let lines = &question.files[0].lines;
        let found = lines[0].below.as_ref().expect("a line above");
        assert_eq!(found[0].text, below);
    }
}

#[test]
fn unseen_characters_are_written_out() {
    for unseen in [
        '\u{61c}',
        '\u{3164}',
        '\u{2800}',
        '\u{fe0f}',
        '\u{e0101}',
        '\u{180e}',
        '\u{34f}',
        '\u{a0}',
    ] {
        let path = format!("ci/a{unseen}.sh");
        let file = &question(&[created(&path, &format!("b{unseen}"))]).files[0];
        let code = unseen.escape_unicode();
        assert_eq!(file.path, format!("ci/a{code}.sh"));
        assert_eq!(file.lines[0].parts[0].text, format!("b{code}"));
    }
}

/// Nobody can tell whether such a file is a part of a check, or what is checked.
#[test]
fn a_file_that_is_only_named_says_where() {
    const CI: &str = ".github/workflows/ci.yml";
    let file = |path: &str| Some(ControlFileNamer::File(path.into()));
    let namers = |changed: &[FilePair], base: &[(&str, &str)], command: &str| -> Vec<_> {
        let judged = weakened_from(changed, &used(changed, base, command));
        let files = judged.controls.expect("a question").files;
        files.into_iter().map(|file| file.named_by).collect()
    };
    let changed = |path: &str| [pair(path, "a = 1\n", "a = 2\n")];
    let style = (".github/style.py", "open('calc.py')\n");
    assert_eq!(namers(&changed("calc.py"), &[style], ""), [file(style.0)]);
    for (path, text) in [
        ("tools/a.sh", "run: tools/a.sh"),
        ("tools/a.sh", "run: x/tools/a.sh"),
        ("tools/a.sh", "run: tools/$TASK.sh"),
        ("tools/flow/a.js", "steps:\n- {uses: ./tools/flow}"),
        ("gate.py", "run: python -m gate"),
        ("src/bin/gate.rs", "run: cargo run --bin gate"),
    ] {
        let base = [(CI, text), ("justfile", "a:\n    b\n")];
        assert_eq!(namers(&changed(path), &base, ""), [file(CI)], "{path}");
    }
    let command = Some(ControlFileNamer::TestCommand);
    assert_eq!(namers(&changed("a.sh"), &[], "sh a.sh"), [command]);
    // A file that moved, by its name before.
    let moved = [renamed("calc.py", "b.py", "a\n", "b\n")];
    assert_eq!(namers(&moved, &[style], ""), [file(style.0)]);
    // What controls the checks by itself, also if something names it.
    let base = [(CI, "run: just a; ci/a.sh clippy.toml justfile own.toml")];
    for path in ["ci/a.sh", "clippy.toml", "justfile", "own.toml"] {
        assert_eq!(namers(&changed(path), &base, ""), [None], "{path}");
    }
    let moved = [renamed("justfile", "calc.py", "a\n", "b\n")];
    assert_eq!(namers(&moved, &[style], ""), [None]);
    // Nobody knows what counts, so no name says why.
    let many: String = (0..3000).map(|i| format!("a/{i}*\n")).collect();
    let base = [style, ("ci/a.sh", &many)];
    assert_eq!(namers(&changed("calc.py"), &base, ""), [None]);
    // The same if the command names the file, before or after there were too many.
    for command in [format!("{many}calc.py"), format!("calc.py\n{many}")] {
        assert_eq!(namers(&changed("calc.py"), &[], &command), [None]);
    }
    let in_one_line = many.replace('\n', " ") + "calc.py";
    assert_eq!(namers(&changed("calc.py"), &[], &in_one_line), [None]);
    // Too many files for these patterns.
    let some: String = (0..1900).map(|i| format!("a/{i}*\n")).collect();
    let others = (0..1100).map(|i| pair(&format!("b/{i}.py"), "a\n", "b\n"));
    let files: Vec<_> = changed("calc.py").into_iter().chain(others).collect();
    let judged = weakened_from(&files, &used(&files, &[], &format!("calc.py\n{some}")));
    let asked = judged.controls.expect("a question").files;
    assert_eq!(asked[0].path, "calc.py");
    assert!(asked.iter().all(|file| file.named_by.is_none()));
}

/// Nobody has seen what it leads to, so the name alone says too little.
#[test]
fn a_link_that_a_check_names_is_more_than_named() {
    let to = |to: &str| Some(Text::Link(to.into()));
    let commit = |id: &str| Some(Text::Submodule(id.into()));
    for (was, now) in [(to("a"), to("b")), (commit("a"), commit("b"))] {
        let file = FilePair {
            was,
            now,
            ..pair("tools/pay", "", "")
        };
        let files = [file];
        let judged = weakened_from(&files, &used(&files, &[], "sh tools/pay"));
        assert_eq!(judged.controls.expect("a question").files[0].named_by, None);
    }
}

/// A file that a link makes a workflow decides what is checked under each of its names.
#[test]
fn a_file_behind_the_name_of_a_workflow_is_more_than_named() {
    let link = |path: &str, to: &str| (path.to_string(), to.to_string());
    let link = link(".github/workflows/ci.yml", "../../tools/a.py");
    let paths = vec![link.0.clone(), "tools/a.py".to_string()];
    let named_by = |links: &[(String, String)]| {
        let mut wanted = WantedTexts::new(paths.clone(), links, "tools/a.py");
        for path in wanted.wanted() {
            wanted.read(&path, &Text::Whole("a\n".into()));
        }
        let used = wanted.done().expect("all texts");
        let judged = weakened_from(&[pair("tools/a.py", "a\n", "b\n")], &used);
        judged.controls.expect("a question").files[0]
            .named_by
            .clone()
    };
    assert_eq!(named_by(&[]), Some(ControlFileNamer::TestCommand));
    assert_eq!(named_by(&[link]), None);
}

#[test]
fn the_name_of_a_namer_hides_nothing() {
    let files = [pair("calc.py", "a\n", "b\n")];
    let base = [(".github/a\u{202e}.py", "open('calc.py')\n")];
    let judged = weakened_from(&files, &used(&files, &base, ""));
    let file = &judged.controls.expect("a question").files[0];
    let shown = ControlFileNamer::File(".github/a\\u{202e}.py".into());
    assert_eq!(file.named_by, Some(shown));
}
