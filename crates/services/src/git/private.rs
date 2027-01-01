//! Files that look like a key or a login. They never get into a commit by
//! themselves, nor to an AI that helps with a review. This finds what lies there by
//! mistake, not what someone hides.

use std::ffi::OsStr;
use std::path::Path;

use super::aside::original;
use crate::clean::{clean_but_tabs, without_colors};
use crate::domain::{is_long_line, key_edges};

const NAMES: [&str; 9] = [
    ".env",
    ".git-credentials",
    ".htpasswd",
    ".netrc",
    ".pypirc",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "id_rsa",
];
const ENDS: [&str; 7] = ["jks", "kdbx", "key", "keystore", "p12", "pfx", "ppk"];
/// After `.env.`: these show others what to fill in.
const EXAMPLES: [&str; 5] = ["defaults", "dist", "example", "sample", "template"];
/// So many in a row look like the middle of a key. A picture can look the same.
const LONG_LINES: usize = 3;
/// The first line of a key has so many. Nothing that is cleaned away stands for one.
const DASHES: usize = 10;

/// `start` is the beginning of the content. The name of a rescued file counts as
/// it was before.
pub(crate) fn is_private(path: &Path, start: &[u8]) -> bool {
    let name = original(path.file_name().unwrap_or_default());
    let name = name.to_string_lossy().to_lowercase();
    let end = Path::new(&name).extension().and_then(OsStr::to_str);
    let is_example = end.is_some_and(|end| EXAMPLES.contains(&end));
    NAMES.contains(&name.as_str())
        || end.is_some_and(|end| ENDS.contains(&end))
        || (name.starts_with(".env.") && !is_example)
        || has_key(start)
}

/// Looks for the line that such a file begins with, for any kind of key.
fn has_key(text: &[u8]) -> bool {
    // Most files have none, and a merge can ask about thousands of them.
    let mut dashes = text.iter().filter(|byte| **byte == b'-');
    if dashes.nth(DASHES - 1).is_none() {
        return false;
    }
    let text = clean_but_tabs(&String::from_utf8_lossy(text));
    text.lines().map(str::trim).any(|line| {
        // In code, something else is in this line too. The whole key can be.
        let mut edges = key_edges(line);
        let first = edges.next();
        let is_first = first
            .as_ref()
            .is_some_and(|edge| edge.is_begin && edge.at.start == 0);
        let last = edges.last().or(first);
        is_first && last.is_some_and(|edge| edge.at.end == line.len())
    })
}

/// Whether a private key is in these lines, or a part of one: the first line, the last one,
/// or some from the middle. A key that is whole within one line can be taken out there.
pub(crate) fn have_key<'a>(lines: impl IntoIterator<Item = &'a str>) -> bool {
    let mut long = 0;
    lines.into_iter().any(|line| {
        let line = without_colors(&clean_but_tabs(line));
        long = if is_long_line(&line) { long + 1 } else { 0 };
        long == LONG_LINES || has_part_of_key(&line)
    })
}

/// Whether a key goes on after this line, or began before it.
fn has_part_of_key(line: &str) -> bool {
    let mut is_inside = false;
    for edge in key_edges(line) {
        if !edge.is_begin && !is_inside {
            return true;
        }
        is_inside = edge.is_begin;
    }
    is_inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_content_of_keys_are_known() {
        let is = |path: &str| is_private(Path::new(path), b"");
        for path in [
            ".env",
            "a/.ENV",
            ".env.production",
            ".env.example.local",
            "keys/id_rsa",
            "a.P12",
            "server.key",
            "server.key.cruisectl-1",
            "ID_RSA.cruisectl-12.cruisectl-3",
        ] {
            assert!(is(path), "{path}");
        }
        for path in [
            ".env.example",
            ".env.sample",
            ".env.example.cruisectl-1",
            "server.key.cruisectl-",
            "server.key.cruisectl-x",
            "env",
            "env.rs",
            ".envrc",
            "id_rsa.pub",
            "key",
            "key.rs",
            "a.pem",
        ] {
            assert!(!is(path), "{path}");
        }
        // Put together, or scanners take this file for one with keys.
        let line = |kind: &str| format!("-----BEGIN {kind}-----");
        let has = |text: &str| is_private(Path::new("a.pem"), text.as_bytes());
        assert!(has(&(line("PRIVATE KEY") + "\r\nabc")));
        assert!(has(&(line("PGP PRIVATE KEY BLOCK") + "\n")));
        assert!(has(&format!("x\n{}\n", line("RSA PRIVATE KEY"))));
        assert!(!has(&line("PUBLIC KEY")));
        assert!(!has(&format!("find(\"{}\")", line("PRIVATE KEY"))));
        assert!(!has(&line("PRIVATE KEY").replace("BEGIN", "END")));
        assert!(!has(&format!("{} is how it begins", line("PRIVATE KEY"))));
        // Settings often have room for one line only.
        let end = line("PRIVATE KEY").replace("BEGIN", "END");
        for between in ["abc", "\\nabc\\n", " abc "] {
            let key = format!("{}{between}{end}", line("PRIVATE KEY"));
            assert!(has(&key), "{between}");
            assert!(has(&(key.clone() + &key)), "{between}");
            assert!(!has(&format!("find(\"{key}\")")), "{between}");
            assert!(!has(&format!("key: {key}")), "{between}");
            assert!(!has(&(key + " in one line")), "{between}");
        }
        // Some programs write a mark before the first line, and pages have odd spaces.
        assert!(has(&format!("\u{feff}{}\nabc", line("PRIVATE KEY"))));
        assert!(has(&line("PRIVATE\u{a0}KEY")));
        assert!(has(&format!("\t{} \n", line("PRIVATE  KEY"))));
    }

    #[test]
    fn a_part_of_a_key_is_enough() {
        let edge = |word: &str| format!("-----{word} PRIVATE KEY-----");
        let (begin, end) = (edge("BEGIN"), edge("END"));
        let long = "a1B2".repeat(16);
        let whole = format!("\"{begin}\\nabc\\n{end}\"");
        let quoted = format!("    \"{long}\\n\",");
        let nearly = &long[..59];
        for (lines, expected) in [
            (vec!["a", &begin], true),
            (vec![&format!("\"{}", begin.replace(' ', "\u{ad} "))], true),
            (vec![&end, "a"], true),
            (vec![&end.replace("END", "END\u{1b}[0m")], true),
            (vec![&format!("+ \"{end}\\n\"")], true),
            (vec![&end.replace(' ', "\u{202f}")], true),
            (vec![&whole], false),
            (vec![&format!("{whole} {begin}")], true),
            (vec![&format!("{end} {whole}")], true),
            (vec!["a", &long, &long, &long], true),
            (vec![&quoted, &quoted, &quoted], true),
            (vec![&long, &long, "a", &long], false),
            (vec![nearly, nearly, nearly], false),
            (vec![&format!("{long} a.rs"); 3], false),
            // Checksums, and a path.
            (vec![&long.to_lowercase(); 3], false),
            (vec![&long.to_uppercase(); 3], false),
            (vec![&long.replacen("a1", "a1.", 1); 3], false),
            (vec![&long.replace(['1', '2'], "/"); 3], false),
            (vec![], false),
        ] {
            assert_eq!(have_key(lines.iter().copied()), expected, "{}", lines.len());
        }
    }
}
