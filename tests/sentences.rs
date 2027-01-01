//! Keeps the sentences that several parts say in one place.

use std::fs;
use std::path::{Path, PathBuf};

/// The files with these sentences. Nobody else writes one of them.
const SHARED: [&str; 2] = ["src/engine/text.rs", "crates/services/src/ports/error.rs"];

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
            let code = text.split("#[cfg(test)]\nmod tests {").next();
            look(&path, code.unwrap_or_default());
        }
    }
}

/// Otherwise somebody changes a sentence there, and another part goes on saying the old one.
#[test]
fn no_other_file_writes_a_shared_sentence() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let shared = SHARED.map(|file| root.join(file));
    let files = shared
        .each_ref()
        .map(|file| fs::read_to_string(file).expect("a source file"));
    let sentences: Vec<&str> = files
        .iter()
        .flat_map(|code| code.split("&str =").skip(1))
        .filter_map(|rest| Some(rest.trim_start().split_once("\";")?.0))
        .collect();
    assert!(sentences.len() > 30, "{sentences:?}");

    let mut looked_at = 0;
    let mut copies = Vec::new();
    for folder in ["src", "crates/services/src"] {
        each(root.join(folder), &mut |path, code| {
            looked_at += 1;
            if shared.iter().any(|file| file == path) {
                return;
            }
            let found = sentences
                .iter()
                .filter(|sentence| code.contains(**sentence));
            copies.extend(found.map(|sentence| format!("{}: {sentence}", path.display())));
        });
    }
    assert!(looked_at > 300, "{looked_at}");
    assert!(copies.is_empty(), "take these from {SHARED:?}: {copies:#?}");
}
