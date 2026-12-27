//! Whether an agent learns anything from a guide.

/// The files that agents read first. They are looked at by themselves.
const GUIDES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];

/// Files that somebody would name as another guide.
const ENDINGS: [&str; 8] = [
    ".md",
    ".mdc",
    ".mdx",
    ".markdown",
    ".txt",
    ".rst",
    ".adoc",
    ".org",
];

/// A line of only these and the name of a file sends the reader there, and says no more.
const POINTING: [&str; 62] = [
    "a",
    "about",
    "agent",
    "agents",
    "all",
    "also",
    "always",
    "and",
    "are",
    "as",
    "at",
    "before",
    "both",
    "check",
    "details",
    "docs",
    "documentation",
    "everything",
    "file",
    "files",
    "find",
    "first",
    "follow",
    "for",
    "found",
    "from",
    "go",
    "guide",
    "guidelines",
    "here",
    "in",
    "information",
    "instructions",
    "is",
    "it",
    "look",
    "main",
    "more",
    "must",
    "of",
    "open",
    "our",
    "please",
    "project",
    "read",
    "refer",
    "repo",
    "repository",
    "rules",
    "same",
    "see",
    "start",
    "the",
    "them",
    "then",
    "there",
    "these",
    "this",
    "to",
    "use",
    "with",
    "you",
];

/// Around a word in Markdown or in a sentence. A dot or a slash at the start is part of a path.
const AROUND: [char; 12] = [',', ';', ':', '!', '?', '-', '*', '_', '\'', '~', '+', '|'];

/// Letters without a shape, for which Unicode has no better name.
const WITHOUT_SHAPE: [char; 4] = ['\u{115f}', '\u{1160}', '\u{3164}', '\u{ffa0}'];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Says {
    /// Or it only names the other guide.
    Nothing,
    /// Only that the rules are in this file, which is no guide itself.
    LookAt(String),
    Something,
}

/// Headings and comments say nothing.
pub(super) fn says(guide: &str) -> Says {
    let guide = guide.trim_start_matches('\u{feff}');
    let guide = guide.replace("\r\n", "\n").replace('\r', "\n");
    let text = without_comments(without_front_matter(&guide));
    let mut other = None;
    let mut lines = text.lines().map(str::trim).peekable();
    while let Some(line) = lines.next() {
        let is_underlined = lines.next_if(|next| is_underline(next)).is_some();
        if is_underlined || is_heading(line) || is_fence(line) {
            continue;
        }
        match says_line(line) {
            Says::Something => return Says::Something,
            Says::LookAt(file) => other = other.or(Some(file)),
            Says::Nothing => {}
        }
    }
    other.map_or(Says::Nothing, Says::LookAt)
}

fn says_line(line: &str) -> Says {
    let line = without_names_of_links(line);
    let is_between = |c: char| c.is_whitespace() || "[]()<>\"`".contains(c);
    let mut file = None;
    for word in line.split(is_between) {
        let word = word.trim_end_matches('.').trim_matches(AROUND);
        let word = word.trim_end_matches('.');
        let can_be_seen = |c: char| c.is_alphanumeric() && !WITHOUT_SHAPE.contains(&c);
        if !word.contains(can_be_seen) {
            continue;
        }
        if let Some(name) = names_file(word) {
            let is_guide = GUIDES.contains(&name.trim_start_matches("./"));
            if !is_guide && file.is_none() {
                file = Some(name.to_owned());
            }
        } else if !POINTING.contains(&&*word.to_lowercase()) {
            return Says::Something;
        }
    }
    file.map_or(Says::Nothing, Says::LookAt)
}

/// `@` makes some agents read the file.
fn names_file(word: &str) -> Option<&str> {
    let name = word.trim_start_matches('@');
    let has_sign = name.len() < word.len() && name.contains(['.', '/']);
    let is_page = name.contains("://");
    let lower = name.to_ascii_lowercase();
    let is_text = ENDINGS.iter().any(|ending| lower.ends_with(ending));
    (has_sign || is_page || is_text).then_some(name)
}

/// `[our rules](docs/rules.md)` counts as the file alone.
fn without_names_of_links(line: &str) -> String {
    let mut kept = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once("](") {
        let start = before.rfind('[').unwrap_or(before.len());
        kept.push_str(&before[..start]);
        kept.push(' ');
        rest = after;
    }
    kept + rest
}

/// `#1` is no heading.
fn is_heading(line: &str) -> bool {
    let rest = line.trim_start_matches('#');
    let level = line.len() - rest.len();
    (1..=6).contains(&level) && (rest.is_empty() || rest.starts_with([' ', '\t']))
}

/// Of a heading in the line above. One of `-` could also only separate two parts.
fn is_underline(line: &str) -> bool {
    line.len() > 1 && line.trim_start_matches('=').is_empty()
}

/// The start or the end of a code block.
fn is_fence(line: &str) -> bool {
    let after = ["```", "~~~"]
        .iter()
        .find_map(|sign| line.strip_prefix(sign));
    after.is_some_and(|after| !after.trim_start_matches('`').contains('`'))
}

/// Only tools read it. Without an end, it is none.
fn without_front_matter(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---\n") else {
        return text;
    };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        if line.trim_end() == "---" {
            return &rest[at..];
        }
    }
    text
}

/// A comment without an end counts as text.
fn without_comments(text: &str) -> String {
    let mut kept = String::new();
    let mut rest = text;
    while let Some((before, comment)) = rest.split_once("<!--") {
        // These two are whole comments.
        let short = comment
            .strip_prefix('>')
            .or_else(|| comment.strip_prefix("->"));
        let (inside, after) = match short {
            Some(after) => ("", after),
            None => match comment.split_once("-->") {
                Some(parts) => parts,
                None => break,
            },
        };
        kept.push_str(before);
        kept.push(if inside.contains('\n') { '\n' } else { ' ' });
        rest = after;
    }
    kept + rest
}

#[cfg(test)]
mod tests {
    use super::Says::{Nothing, Something};
    use super::*;

    fn look_at(file: &str) -> Says {
        Says::LookAt(file.into())
    }

    #[test]
    fn a_guide_without_a_word_says_nothing() {
        for empty in [
            "",
            " \n\n",
            "# Guide\n\n## Commands\n###### Six\n#\n",
            "\u{feff}# Guide\n",
            "\u{feff}",
            "\u{200b}\n",
            "\u{fffd}\u{fffd}",
            "\u{3164}",
            "---\n",
            "- \n* \n",
            "---\ntitle: Guide\n---\n",
            "```\n```\n",
            "```sh\n```\n",
            "~~~sh\n~~~\n",
            "Payments\n=====\n",
            "Payments\r\n=====\r\n",
            "<!-- Write something here -->\n",
            "<!--\nLater\n-->\n# Guide",
        ] {
            assert_eq!(says(empty), Nothing, "{empty:?}");
        }
    }

    #[test]
    fn a_guide_with_a_rule_says_something() {
        for full in [
            "Run `npm test`.",
            "npm test",
            "# Guide\rRun `npm test`.\r",
            "# Guide\r\nRun `npm test`.\r\n",
            "#1 rule: run `npm test`",
            "####### Run `npm test`",
            "```sh\nnpm test\n```",
            "```npm test```",
            "---\nRun `npm test`.",
            "---\ntitle: Guide\n---\nRun `npm test`.",
            "Guide\n=====\nRun `npm test`.",
            "Run `npm test`.\n---\n",
            "<!-- a --> Run `npm test`.",
            "<!-- a\nRun `npm test`.",
            "# Head <!-- a\n--> Run `npm test`.",
            "<!--> Run `npm test`.\n<!-- a -->",
            "<!---> Run `npm test`.\n<!-- a -->",
            "テストを実行",
        ] {
            assert_eq!(says(full), Something, "{full:?}");
        }
    }

    #[test]
    fn a_line_that_only_names_the_other_guide_says_nothing() {
        for pointer in [
            "@AGENTS.md\n",
            "\u{feff}@AGENTS.md\n",
            "@./CLAUDE.md",
            "AGENTS.md",
            "@AGENTS.md.",
            "See @AGENTS.md",
            "- @AGENTS.md",
            "[AGENTS.md](AGENTS.md)",
            "`AGENTS.md`",
            "**Read AGENTS.md first.**",
            "All rules are in [AGENTS.md](./AGENTS.md).",
            "Our [rules for code](AGENTS.md)",
            "# Guide\n\nRead AGENTS.md\n",
        ] {
            assert_eq!(says(pointer), Nothing, "{pointer:?}");
        }
    }

    #[test]
    fn a_line_that_only_names_another_file_says_which() {
        for (pointer, file) in [
            ("@docs/gone.md", "docs/gone.md"),
            ("docs/gone.md", "docs/gone.md"),
            ("../shared/AGENTS.md", "../shared/AGENTS.md"),
            ("See @docs/rules", "docs/rules"),
            (
                "Read [how we build](docs/Build.MD), please.",
                "docs/Build.MD",
            ),
            ("See https://example.com/rules", "https://example.com/rules"),
            ("@AGENTS.md\n@one.md\n@two.md", "one.md"),
            ("Follow AGENTS.md and CONTRIBUTING.md.", "CONTRIBUTING.md"),
        ] {
            assert_eq!(says(pointer), look_at(file), "{pointer:?}");
        }
    }

    #[test]
    fn a_name_beside_a_rule_changes_nothing() {
        for full in [
            "@AGENTS.md\nRun `npm test`.",
            "@docs/rules.md\n\nRun `npm test`.",
            "Never change docs/api.md.",
            "Use ./build.sh",
        ] {
            assert_eq!(says(full), Something, "{full:?}");
        }
    }
}
