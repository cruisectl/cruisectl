//! The code of the UI, for tests that keep something in one place.

use std::fs;
use std::path::PathBuf;

/// Calls this with the name and the code of each file, without those of tests.
pub fn each(mut look: impl FnMut(&str, &str)) {
    let ui = concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/ui");
    let mut folders = vec![PathBuf::from(ui)];
    let mut looked_at = 0;
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let name = path.to_string_lossy().replace('\\', "/");
            if name.contains("tests") {
                continue;
            }
            let text = fs::read_to_string(&path).expect("a source file");
            let code = text.split("#[cfg(test)]\nmod tests {").next();
            look(&name, code.unwrap_or_default());
            looked_at += 1;
        }
    }
    assert!(looked_at > 100, "{looked_at}");
}
