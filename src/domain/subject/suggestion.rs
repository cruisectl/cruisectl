//! What somebody would put in the place of the lines that a comment is about.

use std::ops::Range;

const FENCE: &str = "```";

/// Which lines of this text are suggested ones, for each block of them.
pub fn suggestions(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    // Another block of code can show how to write a suggestion.
    let mut other_fence = None;
    let mut lines = text.lines().enumerate();
    while let Some((at, line)) = lines.next() {
        let mark = line.trim_start();
        let ticks = mark.len() - mark.trim_start_matches('`').len();
        let rest = mark[ticks..].trim();
        let is_fence = ticks >= FENCE.len();
        let closes = |open: usize| is_fence && ticks >= open && rest.is_empty();
        if let Some(open) = other_fence {
            other_fence = (!closes(open)).then_some(open);
        } else if is_fence && rest == "suggestion" {
            let ends = |line: &&str| {
                let line = line.trim();
                line.len() >= ticks && line.trim_matches('`').is_empty()
            };
            let suggested = lines.by_ref().take_while(|(_, line)| !ends(line));
            let start = at + 1;
            found.push(start..start + suggested.count());
        } else if is_fence && !rest.contains('`') {
            other_fence = Some(ticks);
        }
    }
    found
}

/// Whether a line begins or ends a block of code here. GitHub can see that differently.
pub fn is_fence(line: &str) -> bool {
    line.trim_start().starts_with(FENCE)
}
