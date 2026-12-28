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
    /// It names this file, and nobody can tell whether it says anything besides.
    LookAt(String),
    Something,
}

/// Headings and comments say nothing.
pub(super) fn says(guide: &str) -> Says {
    let guide = guide.trim_start_matches('\u{feff}');
    let guide = guide.replace("\r\n", "\n").replace('\r', "\n");
    let text = without_comments(without_front_matter(&guide));
    let mut other = None;
    let mut is_code = false;
    let mut lines = text.lines().map(without_quote).peekable();
    while let Some(line) = lines.next() {
        if is_fence(line) {
            is_code = !is_code;
            continue;
        }
        if is_heading(line) {
            continue;
        }
        let mut sentence = line.to_owned();
        let mut last = line;
        while !is_code && is_open(last) {
            let Some(next) = lines.next_if(|next| goes_on(next)) else {
                break;
            };
            sentence.push(' ');
            sentence.push_str(next);
            last = next;
        }
        if lines.next_if(|next| is_underline(next)).is_some() {
            continue;
        }
        match says_sentence(&sentence) {
            Says::Something => return Says::Something,
            Says::LookAt(file) => other = other.or(Some(file)),
            Says::Nothing => {}
        }
    }
    other.map_or(Says::Nothing, Says::LookAt)
}

/// `> ` stands before each line of a quote or a note.
fn without_quote(line: &str) -> &str {
    line.trim_start_matches(|c: char| c == '>' || c.is_whitespace())
        .trim_end()
}

/// Whether its sentence can go on in the next line. The name of a file alone is complete.
fn is_open(line: &str) -> bool {
    let line = line.trim_end_matches(['*', '_', '`', '"', ')']);
    let has_end = line.ends_with(['.', '!', '?', ':']);
    let line = without_names_of_links(line);
    let is_name_alone = words(&line).all(|word| names_file(word).is_some());
    !has_end && !is_name_alone
}

/// Whether this line can belong to the sentence before it.
fn goes_on(line: &str) -> bool {
    let number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let is_numbered = number.len() < line.len() && number.starts_with(['.', ')']);
    let has_sign = ["- ", "* ", "+ ", "|"]
        .iter()
        .any(|sign| line.starts_with(sign));
    let is_item = is_numbered || has_sign;
    !(line.is_empty() || is_item || is_heading(line) || is_fence(line) || is_underline(line))
}

/// A list of words can't tell a rule from a hint where to read. So a sentence that names a
/// file and has other words too is left to the user.
fn says_sentence(sentence: &str) -> Says {
    let sentence = without_names_of_links(sentence);
    let mut guide = None;
    let mut file = None;
    let mut has_more = false;
    for word in words(&sentence) {
        match names_file(word) {
            Some(name) if GUIDES.contains(&name.trim_start_matches("./")) => {
                guide = guide.or(Some(name));
            }
            Some(name) => file = file.or(Some(name)),
            None => has_more |= !POINTING.contains(&&*word.to_lowercase()),
        }
    }
    match file.or(guide.filter(|_| has_more)) {
        Some(name) => Says::LookAt(name.to_owned()),
        None if has_more => Says::Something,
        None => Says::Nothing,
    }
}

/// Those that can be seen, without the signs around them.
fn words(text: &str) -> impl Iterator<Item = &str> {
    let is_between = |c: char| c.is_whitespace() || "[](){}<>\"`".contains(c);
    let can_be_seen = |c: char| c.is_alphanumeric() && !WITHOUT_SHAPE.contains(&c);
    text.split(is_between)
        .map(|word| {
            let word = word.trim_end_matches('.').trim_matches(AROUND);
            word.trim_end_matches('.')
        })
        .filter(move |word| word.contains(can_be_seen))
}

/// `@` makes some agents read the file. What follows a `#` is a part of it.
fn names_file(word: &str) -> Option<&str> {
    let name = word.trim_start_matches('@');
    let name = name.split_once('#').map_or(name, |(file, _)| file);
    let has_sign = word.starts_with('@') && name.contains(['.', '/']);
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
            "> # Payments\n",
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
            "AGENTS.md#commands",
            "{{AGENTS.md}}",
            "[rules](AGENTS.md#commands)",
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
            ("See docs/one.md and docs/two.md", "docs/one.md"),
            ("docs/rules.md#testing", "docs/rules.md"),
        ] {
            assert_eq!(says(pointer), look_at(file), "{pointer:?}");
        }
    }

    #[test]
    fn a_name_in_a_sentence_with_other_words_is_left_to_the_user() {
        for (unclear, file) in [
            ("See AGENTS.md for coding guidelines.", "AGENTS.md"),
            ("Claude Code should read AGENTS.md.", "AGENTS.md"),
            ("Siehe ./AGENTS.md", "./AGENTS.md"),
            ("<agents>@AGENTS.md</agents>", "AGENTS.md"),
            ("Never change docs/api.md.", "docs/api.md"),
            ("Run `npm test`, see docs/test.md", "docs/test.md"),
            (
                "Wer hier arbeitet, liest AGENTS.md und docs/a.md",
                "docs/a.md",
            ),
        ] {
            assert_eq!(says(unclear), look_at(file), "{unclear:?}");
        }
    }

    #[test]
    fn a_sentence_can_go_on_in_the_next_line() {
        let unclear = "The conventions are in\n.github/rules.md";
        assert_eq!(says(unclear), look_at(".github/rules.md"));
        for unclear in [
            "See AGENTS.md for coding\nguidelines and conventions.",
            "The conventions of this team\nare written down in AGENTS.md.",
            "The conventions\nof this team\nare in\nAGENTS.md",
            "> [!NOTE]\n> The conventions are\n> in AGENTS.md",
            "AGENTS.md und CLAUDE.md\nlesen",
        ] {
            assert_eq!(says(unclear), look_at("AGENTS.md"), "{unclear:?}");
        }
    }

    #[test]
    fn a_line_of_its_own_with_a_rule_says_something() {
        for full in [
            "@AGENTS.md\nRun `npm test`.",
            "[rules](AGENTS.md)\nRun `npm test`.",
            "@docs/rules.md\n\nRun `npm test`.",
            "Read **AGENTS.md first.**\nRun `npm test`.",
            "Run `npm test`:\nSee AGENTS.md",
            "Run `npm test`\n\nSee AGENTS.md",
            "Run `npm test`\n# More\nSee AGENTS.md",
            "- Run `npm test`\n- See AGENTS.md",
            "1. Run `npm test`\n2. See AGENTS.md",
            "| Run `npm test` |\n| See AGENTS.md |",
            "```\nnpm test\ncat AGENTS.md\n```",
            "See AGENTS.md for\n```\ncat AGENTS.md\nnpm test\n```",
            "The rules are\nin AGENTS.md.\nRun `npm test`.",
            "> Run `npm test`.\n> See AGENTS.md",
            "Run `npm test`\n\n=====",
            "See AGENTS.md for more\n=====\nRun `npm test`.",
            "Use ./build.sh",
            "Ask @alice",
        ] {
            assert_eq!(says(full), Something, "{full:?}");
        }
    }

    #[test]
    fn a_heading_can_have_two_lines() {
        assert_eq!(says("Payments\nand more\n====="), Nothing);
    }
}
