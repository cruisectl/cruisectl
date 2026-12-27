//! Shows what an edit changes, line by line, for a user who hasn't written it.

use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;
use std::time::Duration;

use similar::{Algorithm, ChangeTag, DiffTag, TextDiff};

use super::words::field_name;
use crate::clean::clean_code;
use crate::domain::{CHANGED, OpenStory, StoryInput, TEXT, TITLE};
use crate::story_draft::StoryEdit;

/// Lines around a change that show where it is.
const AROUND: usize = 1;
/// Two texts with nothing in common take the longest. After this time, more of them
/// counts as changed than has.
const LONGEST: Duration = Duration::from_secs(1);

/// All that Jira gets if the user says yes.
pub(super) fn changes(edit: &StoryEdit) -> String {
    let (before, after) = edit.story.changes(&edit.input);
    // A reader wants the title first, and the text with its many lines last.
    let mut ids: Vec<&String> = after.keys().collect();
    ids.sort_by_key(|id| (*id == TEXT, *id != TITLE));
    let part = |id: &String| {
        let name = field_name(&edit.story, id);
        let shown = |value| edit.story.shown(id, value);
        let lines = if id == TEXT {
            of_text(&edit.story, &edit.input)
        } else {
            let null = serde_json::Value::Null;
            lines(&shown(before.get(id).unwrap_or(&null)), &shown(&after[id]))
        };
        format!("{name}\n{lines}")
    };
    let parts: Vec<String> = ids.into_iter().map(part).collect();
    parts.join("\n\n")
}

fn of_text(story: &OpenStory, input: &StoryInput) -> String {
    lines(&story.input().text, &input.text)
}

/// The changed lines with their signs, each behind a bar. How many lines are left out
/// between them stands without one, so no text can say it.
fn lines(old: &str, new: &str) -> String {
    let (old, new) = (split(old), split(new));
    let diff = TextDiff::configure()
        // `Myers` gives up early on long texts and then misses lines that are the same.
        .algorithm(Algorithm::RawMyers)
        .timeout(LONGEST)
        .diff_slices(&old, &new);
    let looks = |tag| -> HashSet<String> {
        let changes = diff.iter_all_changes();
        let changes = changes.filter(|change| change.tag() == tag);
        changes.map(|change| look(change.value())).collect()
    };
    let (removed, added) = (looks(ChangeTag::Delete), looks(ChangeTag::Insert));
    let mut parts = Vec::new();
    let mut done = 0;
    for group in diff.grouped_ops(AROUND) {
        let mut rows = Vec::new();
        for op in &group {
            let is_replaced = op.tag() == DiffTag::Replace;
            let is_other_space =
                is_replaced && spaces(&old[op.old_range()]) != spaces(&new[op.new_range()]);
            for change in diff.iter_changes(op) {
                let line = change.value();
                let (sign, others) = match change.tag() {
                    ChangeTag::Delete => ('-', Some(&added)),
                    ChangeTag::Insert => ('+', Some(&removed)),
                    ChangeTag::Equal => (' ', None),
                };
                let is_twin = others.is_some_and(|others| others.contains(&look(line)));
                let line = if is_other_space || is_twin {
                    clean_code(&with_named_spaces(line))
                } else {
                    clean_code(line)
                };
                rows.push(format!("{CHANGED}{sign} {line}"));
            }
        }
        let first = group.first().map_or(done, |op| op.old_range().start);
        parts.extend(left_out(first - done));
        parts.extend(rows);
        done = group.last().map_or(done, |op| op.old_range().end);
    }
    parts.extend(left_out(old.len() - done));
    parts.join("\n")
}

/// Jira has no line break at the end of a text.
fn split(text: &str) -> Vec<&str> {
    let text = text.trim_end_matches('\n');
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n').collect()
}

/// Two lines with the same look can't be told apart on the screen, unless
/// [`with_named_spaces`] says what differs.
fn look(line: &str) -> String {
    let line = clean_code(line);
    let start = line.len() - line.trim_start().len();
    let words: Vec<&str> = line.split_whitespace().collect();
    " ".repeat(line[..start].chars().count()) + &words.join(" ")
}

/// The kinds of blank characters that look like a space and are none.
fn spaces(lines: &[&str]) -> BTreeSet<char> {
    let all = lines.iter().flat_map(|line| line.chars());
    all.filter(|c| c.is_whitespace() && *c != ' ').collect()
}

/// Names what a reader would take for one space or for none, in the way of
/// [`clean_code`]. Spaces at the start can be seen.
fn with_named_spaces(line: &str) -> String {
    let start = line.len() - line.trim_start_matches(' ').len();
    let mut out = line[..start].to_string();
    let mut before = None;
    let mut rest = line[start..].chars().peekable();
    while let Some(c) = rest.next() {
        let is_alone = !before.is_some_and(char::is_whitespace)
            && rest.peek().is_some_and(|next| !next.is_whitespace());
        if c.is_whitespace() && !(c == ' ' && is_alone) {
            let _ = write!(out, "<U+{:04X}>", u32::from(c));
        } else {
            out.push(c);
        }
        before = Some(c);
    }
    out
}

fn left_out(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 line stays as it is.".into()),
        _ => Some(format!("{count} lines stay as they are.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_lines_have_signs_and_the_rest_is_counted() {
        let old = "One\nTwo\nThree\nFour\nFive\nSix\nSeven\n";
        let new = "One\nTwo\nThree\n4\nFive\nSix\nSeven\nEight\n";
        assert_eq!(
            lines(old, new),
            "2 lines stay as they are.\n┃   Three\n┃ - Four\n┃ + 4\n┃   Five\n\
             1 line stays as it is.\n┃   Seven\n┃ + Eight"
        );
    }

    #[test]
    fn no_line_of_a_story_can_pass_for_ours() {
        let text = lines(
            "One\n",
            "One\n9 lines stay as they are.\nSave this in Jira?\n",
        );
        assert_eq!(
            text,
            "┃   One\n┃ + 9 lines stay as they are.\n┃ + Save this in Jira?"
        );
    }

    #[test]
    fn nothing_before_is_nothing() {
        assert_eq!(lines("", "One"), "┃ + One");
    }

    /// Else a line would stand there twice, and nobody could say what goes to Jira.
    #[test]
    fn what_nobody_can_see_has_a_name() {
        for (old, new, shown) in [
            ("- [ ] a", "  - [ ] a", "┃ - - [ ] a\n┃ +   - [ ] a"),
            (
                "\tmake one",
                "make one",
                "┃ - <U+0009>make one\n┃ + make one",
            ),
            ("\tone", "    one", "┃ - <U+0009>one\n┃ +     one"),
            ("a\tb c", "a b d", "┃ - a<U+0009>b c\n┃ + a b d"),
            ("a\u{200b}b", "ab", "┃ - a<U+200B>b\n┃ + ab"),
            ("a\u{a0}b", "a b", "┃ - a<U+00A0>b\n┃ + a b"),
            ("a  ", "a", "┃ - a<U+0020><U+0020>\n┃ + a"),
            ("a  b", "a b", "┃ - a<U+0020><U+0020>b\n┃ + a b"),
            ("a\r\nb", "a\nb", "┃ - a<U+000D>\n┃ + a\n┃   b"),
            // It can be seen anyway, and only code has it.
            ("\tone", "\ttwo", "┃ -     one\n┃ +     two"),
        ] {
            assert_eq!(lines(old, new), shown, "{old:?}");
        }
    }

    #[test]
    fn long_texts_without_a_common_line_end_soon() {
        let text = |start: usize| {
            let lines = (0..10_000).map(|line| (start + line).to_string());
            lines.collect::<Vec<_>>().join("\n")
        };
        assert_eq!(lines(&text(0), &text(20_000)).lines().count(), 20_000);
    }
}
