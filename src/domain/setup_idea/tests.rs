use super::*;

const FILE: &str = ".devcontainer/devcontainer.json";

fn root(files: &[&str], container: Option<&str>) -> RepoRoot {
    RepoRoot {
        files: files.iter().map(ToString::to_string).collect(),
        devcontainer: container.map(|text| DevContainer {
            path: FILE.into(),
            text: Some(text.into()),
        }),
        ..RepoRoot::default()
    }
}

fn command(file: &str, command: &str) -> SetupIdea {
    SetupIdea::Command(SuggestedSetup {
        file: file.into(),
        command: command.into(),
    })
}

fn why(container: &str) -> String {
    match SetupIdea::of(&root(&["package-lock.json"], Some(container))) {
        Some(SetupIdea::Unfit { file, why }) => {
            assert_eq!(file, FILE);
            why
        }
        other => panic!("{container}: {other:?}"),
    }
}

#[test]
fn a_lock_file_tells_the_command() {
    let cases = [
        ("package-lock.json", "npm ci"),
        ("npm-shrinkwrap.json", "npm ci"),
        ("pnpm-lock.yaml", "pnpm install --frozen-lockfile"),
        ("yarn.lock", "yarn install --frozen-lockfile"),
        ("bun.lock", "bun install --frozen-lockfile"),
        ("bun.lockb", "bun install --frozen-lockfile"),
        ("uv.lock", "uv sync --locked"),
        ("composer.lock", "composer install"),
    ];
    for (file, wanted) in cases {
        let found = SetupIdea::of(&root(&["README.md", file], None));
        assert_eq!(found, Some(command(file, wanted)));
    }
}

#[test]
fn two_lock_files_give_no_idea() {
    assert_eq!(
        SetupIdea::of(&root(&["package-lock.json", "yarn.lock"], None)),
        None
    );
    assert_eq!(
        SetupIdea::of(&root(&["uv.lock", "package-lock.json"], None)),
        None
    );
    // Both are of the same tool.
    let both = root(&["npm-shrinkwrap.json", "package-lock.json"], None);
    assert_eq!(
        SetupIdea::of(&both),
        Some(command("package-lock.json", "npm ci"))
    );
}

/// The home folder is gone after the setup, and the agent would find nothing.
#[test]
fn what_installs_into_the_home_folder_is_no_idea() {
    assert_eq!(
        SetupIdea::of(&root(&["yarn.lock", ".yarnrc.yml"], None)),
        None
    );
    let others = ["Cargo.lock", "go.sum", "poetry.lock", "Gemfile.lock"];
    for file in others {
        assert_eq!(SetupIdea::of(&root(&[file], None)), None, "{file}");
    }
    assert_eq!(SetupIdea::of(&RepoRoot::default()), None);
}

#[test]
fn what_people_have_written_comes_before_a_lock_file() {
    let written = r#"{ "image": "node", "postCreateCommand": " npm ci && npm run build " }"#;
    let found = SetupIdea::of(&root(&["package-lock.json"], Some(written)));
    assert_eq!(found, Some(command(FILE, "npm ci && npm run build")));
    for nothing in [
        "{}",
        r#"{ "postCreateCommand": "" }"#,
        r#"{ "postCreateCommand": null }"#,
        r#"{ "postCreateCommand": [] }"#,
    ] {
        let found = SetupIdea::of(&root(&["package-lock.json"], Some(nothing)));
        assert_eq!(
            found,
            Some(command("package-lock.json", "npm ci")),
            "{nothing}"
        );
    }
}

#[test]
fn comments_and_a_last_comma_are_no_mistakes() {
    let written = r#"// "postCreateCommand": "no"
{
  /* "postCreateCommand": "neither" */
  "image": "https://example.com/é", // a comment, with a comma, é
  "features": { "a": [1, 2, ], },
  "postCreateCommand": "echo \"/* , } \" // e", // ]
}
"#;
    let found = SetupIdea::of(&root(&[], Some(written)));
    assert_eq!(found, Some(command(FILE, r#"echo "/* , } " // e"#)));
    let marked = "\u{feff}{ \"postCreateCommand\": \"make\" }";
    assert_eq!(
        SetupIdea::of(&root(&[], Some(marked))),
        Some(command(FILE, "make"))
    );
}

#[test]
fn each_word_of_a_list_stays_one() {
    let written = r#"{ "postCreateCommand": ["bash", "-c", "a 'b' $c", ""] }"#;
    let found = SetupIdea::of(&root(&[], Some(written)));
    assert_eq!(found, Some(command(FILE, r"bash -c 'a '\''b'\'' $c' ''")));
}

/// Nothing else stands in its place, since that isn't what the repo wants.
#[test]
fn a_setup_that_cannot_be_taken_over_is_named() {
    for text in ["", "{", "[]", "{ \"postCreateCommand\": \"a", "/*", "{} }"] {
        assert_eq!(why(text), "can't be read", "{text}");
    }
    let unreadable = RepoRoot {
        devcontainer: Some(DevContainer {
            path: FILE.into(),
            text: None,
        }),
        ..root(&["package-lock.json"], None)
    };
    let found = SetupIdea::of(&unreadable);
    assert!(matches!(found, Some(SetupIdea::Unfit { .. })), "{found:?}");
    for value in ["1", "true", "[\"a\", 1]"] {
        let text = format!("{{ \"postCreateCommand\": {value} }}");
        assert_eq!(why(&text), "has a setup that can't be read");
    }
    let several = r#"{ "postCreateCommand": { "a": "npm ci", "b": "make" } }"#;
    assert_eq!(why(several), "has several commands as its setup");
}

#[test]
fn a_command_for_the_container_alone_is_no_suggestion() {
    for name in [
        "${containerWorkspaceFolder}",
        "${localWorkspaceFolderBasename}",
        "${localEnv:HOME}",
        "${containerEnv:PATH}",
        "${devcontainerId}",
    ] {
        let text = format!(r#"{{ "postCreateCommand": "ls {name}" }}"#);
        assert_eq!(why(&text), "has a setup that only works in its container");
    }
    let own = r#"{ "postCreateCommand": "echo ${HOME} $CRUISECTL_PORT" }"#;
    let found = SetupIdea::of(&root(&[], Some(own)));
    assert_eq!(found, Some(command(FILE, "echo ${HOME} $CRUISECTL_PORT")));
}

#[test]
fn a_command_that_cannot_be_shown_as_it_is_is_refused() {
    // The reason is true for each: a tab and what a terminal obeys are ASCII too.
    let (lines, signs) = (
        "has a setup with several lines",
        "has a setup with more than visible ASCII characters and spaces",
    );
    for (hidden, unfit) in [
        ("\\n", lines),
        ("\\r", lines),
        ("\\t", signs),
        ("\\u001b[2K", signs),
        ("\\u202e", signs),
        ("\\u200b", signs),
        ("\u{e9}", signs),
    ] {
        let text = format!(r#"{{ "postCreateCommand": "npm ci{hidden}rm x" }}"#);
        assert_eq!(why(&text), unfit, "{hidden}");
    }
    let with = |letters: usize| format!(r#"{{ "postCreateCommand": "{}" }}"#, "x".repeat(letters));
    assert_eq!(why(&with(201)), "has a setup with more than 200 characters");
    let found = SetupIdea::of(&root(&[], Some(&with(200))));
    assert_eq!(found, Some(command(FILE, &"x".repeat(200))));
}

#[test]
fn a_command_without_a_letter_is_none() {
    for command in ["", " "] {
        let setup = SuggestedSetup {
            file: FILE.into(),
            command: command.into(),
        };
        assert!(!setup.can_be_shown(), "{command:?}");
    }
}

/// The form shows them as something that they aren't, or as nothing.
#[test]
fn a_command_with_more_than_plain_letters_is_not_shown() {
    let blank = [
        '\u{a0}', '\u{200a}', '\u{3000}', '\u{2800}', '\u{3164}', '\t', '\n',
    ];
    let unknown = [
        '\u{e000}', '\u{378}', '\u{430}', '\u{301}', '\u{7f}', '\u{202e}',
    ];
    for c in blank.into_iter().chain(unknown) {
        for command in [c.to_string(), format!("npm ci{c}x"), format!("npm ci{c}")] {
            let setup = SuggestedSetup {
                file: FILE.into(),
                command,
            };
            assert!(!setup.can_be_shown(), "{setup:?}");
        }
    }
    let setup = SuggestedSetup {
        file: FILE.into(),
        command: "make \"a b\" && echo ~/$X | tee 'c' # 100%".into(),
    };
    assert!(setup.can_be_shown());
}
