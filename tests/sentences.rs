//! Keeps the sentences that several parts say in one place.

use std::fs;
use std::path::{Path, PathBuf};

/// The files with these sentences. Nobody else writes one of them.
const SHARED: [&str; 3] = [
    "src/engine/text.rs",
    "crates/base/src/ports/error.rs",
    "crates/domain/src/domain/told.rs",
];

const SEARCHED: [&str; 8] = [
    "src",
    "crates/demo/src",
    "crates/services/src",
    "crates/agents/src",
    "crates/git/src",
    "crates/base/src",
    "crates/domain/src",
    "crates/window/src",
];
/// The only copy that is still there. Don't add any.
const STILL_THERE: (&str, &str) = (
    "crates/window/src/ui/app/undoing.rs",
    "\"Nothing to undo.\"",
);

/// In bytes. Shorter parts of a text with gaps are phrases that anybody may use.
const LONG_ENOUGH: usize = 24;

/// Calls this with the path and the code of each file below `folder`, without those of tests.
fn each(folder: PathBuf, look: &mut impl FnMut(&Path, &str)) {
    for entry in fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        let name = path.to_string_lossy();
        if name.contains("tests") || name.ends_with("src/engine/with_jira") {
            continue;
        }
        if path.is_dir() {
            each(path, look);
        } else {
            let text = fs::read_to_string(&path).expect("a source file");
            look(&path, &code_of(&text));
        }
    }
}

/// Without the tests and comments in it, and with each text on one line, however it is broken
/// there.
fn code_of(text: &str) -> String {
    let code = text.split("#[cfg(test)]\nmod tests {").next();
    let lines = code.unwrap_or_default().lines().map(str::trim_start);
    let mut joined = String::new();
    for line in lines.filter(|line| !line.starts_with("//")) {
        match line.strip_suffix('\\') {
            Some(line) => joined.push_str(line),
            None => joined.extend([line, "\n"]),
        }
    }
    joined
}

/// The constants as a whole, with their quotes, and the long parts of texts with gaps.
fn sentences_in(code: &str) -> Vec<String> {
    let constants = code.split("&str =").skip(1);
    let constants = constants.filter_map(|rest| {
        let (text, _) = rest.trim_start().split_once("\";")?;
        Some(format!("{text}\""))
    });
    let texts = code.split("format!(").skip(1).filter_map(|rest| {
        let (text, _) = rest.trim_start().strip_prefix('"')?.split_once('"')?;
        Some(text)
    });
    let parts = texts.flat_map(|text| text.split(['{', '}']).step_by(2));
    let parts = parts.filter(|part| part.len() >= LONG_ENOUGH);
    constants.chain(parts.map(str::to_string)).collect()
}

/// Otherwise somebody changes a sentence there, and another part goes on saying the old one.
#[test]
fn no_other_file_writes_a_shared_sentence() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let shared = SHARED.map(|file| root.join(file));
    let sentences: Vec<String> = shared
        .iter()
        .map(|file| fs::read_to_string(file).expect("a source file"))
        .flat_map(|text| sentences_in(&code_of(&text)))
        .collect();
    assert!(sentences.len() > 30, "{sentences:?}");

    let mut looked_at = 0;
    let mut copies = Vec::new();
    for folder in SEARCHED {
        each(root.join(folder), &mut |path, code| {
            looked_at += 1;
            if shared.iter().any(|file| file == path) {
                return;
            }
            let found = sentences
                .iter()
                .filter(|sentence| code.contains(sentence.as_str()));
            let found = found.filter(|sentence| {
                !(path.ends_with(STILL_THERE.0) && sentence.as_str() == STILL_THERE.1)
            });
            copies.extend(found.map(|sentence| format!("{}: {sentence}", path.display())));
        });
    }
    assert!(looked_at > 300, "{looked_at}");
    assert!(copies.is_empty(), "take these from {SHARED:?}: {copies:#?}");
}

#[test]
fn a_copy_is_found_however_it_is_written() {
    let shared = "pub const LATE: &str = \"You're offline. Nothing \\\n    was changed.\";\n\
        fn moved(name: &str) -> String {\n    format!(\n        \"Somebody changed {name} \\\n         \
        in the meantime. Look at it again.\"\n    )\n}\n";
    let found = sentences_in(&code_of(shared));
    assert_eq!(
        found,
        [
            "\"You're offline. Nothing was changed.\"",
            " in the meantime. Look at it again."
        ]
    );

    let copies = "    says(\n        \"You're offline. \\\n         Nothing was changed.\",\n    );\n\
        format!(\"Somebody changed {it} in the \\\n    meantime. Look at it again.\");";
    let copies = code_of(copies);
    assert!(
        found.iter().all(|sentence| copies.contains(sentence)),
        "{copies}"
    );
    assert_eq!(code_of("// You're offline.\n"), "");
}
