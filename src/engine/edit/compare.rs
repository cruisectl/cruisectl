//! Shows what an edit changes, line by line, for a user who hasn't written it.

use std::fmt::Write as _;
use std::time::Duration;

use similar::{ChangeTag, TextDiff};

use super::words::field_name;
use crate::domain::{OpenStory, StoryInput, TEXT, TITLE, quoted};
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
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let diff = TextDiff::configure()
        .timeout(LONGEST)
        .diff_slices(&old, &new);
    let mut parts = Vec::new();
    let mut done = 0;
    for group in diff.grouped_ops(AROUND) {
        let mut text = String::new();
        let changes = group.iter().flat_map(|op| diff.iter_changes(op));
        for change in changes {
            let sign = match change.tag() {
                ChangeTag::Delete => '-',
                ChangeTag::Insert => '+',
                ChangeTag::Equal => ' ',
            };
            let _ = writeln!(text, "{sign} {}", change.value());
        }
        let first = group.first().map_or(done, |op| op.old_range().start);
        parts.extend(left_out(first - done));
        parts.push(quoted(&text));
        done = group.last().map_or(done, |op| op.old_range().end);
    }
    parts.extend(left_out(old.len() - done));
    parts.join("\n")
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
            "2 lines stay as they are.\n│   Three\n│ - Four\n│ + 4\n│   Five\n\
             1 line stays as it is.\n│   Seven\n│ + Eight"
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
            "│   One\n│ + 9 lines stay as they are.\n│ + Save this in Jira?"
        );
    }

    #[test]
    fn nothing_before_is_nothing() {
        assert_eq!(lines("", "One"), "│ + One");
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
