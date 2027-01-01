//! Reads comments, which are Markdown. Hidden characters go, and beside such a comment is what
//! somebody sees who has to judge it: with their names.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag};

use super::log_text::{MAX_TEXT_LINES, first_lines, named_text};
use crate::domain::{is_fence, suggestions};

#[cfg(test)]
mod tests;

pub(super) struct CommentText {
    /// Safe to show, and not too long.
    pub text: String,
    /// See [`Remark::named`](crate::domain::Remark::named).
    pub named: Option<String>,
    /// Whether there is more of it.
    pub is_cut: bool,
}

impl CommentText {
    pub fn of(text: &str) -> Self {
        let (safe, is_cut) = first_lines(text);
        Self {
            named: named(text, &safe),
            text: safe,
            is_cut,
        }
    }
}

/// Names what can mislead. In code, that is everything hidden, since somebody may take it
/// over. Code is what GitHub takes for it, and also what we show as a suggestion.
fn named(text: &str, safe: &str) -> Option<String> {
    let lines = lines_of(text);
    // Most comments end here, before anybody reads their Markdown.
    let has_any = |(_, line): &(usize, &str)| named_text(line, |_| true).is_some();
    if !lines.iter().any(has_any) {
        return None;
    }
    let end = lines.last().map_or(0, |(start, line)| start + line.len());
    let code = code_in(&text[..end]);
    let is_code = |at: usize| {
        let next = code.partition_point(|place| place.end <= at);
        code.get(next).is_some_and(|place| place.contains(&at))
    };
    // One that looks like a mark only without its hidden characters is none on GitHub. With
    // their names, it is none for us either.
    let is_mark: Vec<_> = safe.split('\n').map(is_fence).collect();
    let name = |is_whole: &dyn Fn(usize) -> bool| {
        let mut has_names = false;
        let lines = lines.iter().zip(safe.split('\n')).enumerate();
        let lines = lines.map(|(index, ((start, line), safe))| {
            let is_named = |at: usize| is_whole(index) || is_code(start + at);
            let named = named_text(line, is_named);
            has_names |= named.is_some();
            named.unwrap_or_else(|| safe.into())
        });
        let lines: Vec<String> = lines.collect();
        has_names.then(|| lines.join("\n"))
    };
    let is_whole = |index: usize| is_mark.get(index) == Some(&true);
    let first = name(&is_whole);
    let suggested = suggestions(first.as_deref().unwrap_or(safe));
    let is_suggested = |index: usize| suggested.iter().any(|lines| lines.contains(&index));
    name(&|index| is_whole(index) || is_suggested(index))
}

/// Those that are shown, and where each one starts. What ends a line in files from Windows
/// isn't part of it.
fn lines_of(text: &str) -> Vec<(usize, &str)> {
    let mut start = 0;
    let lines = text.split('\n').take(MAX_TEXT_LINES).map(|line| {
        let at = start;
        start += line.len() + 1;
        (at, line.strip_suffix('\r').unwrap_or(line))
    });
    lines.collect()
}

/// Where GitHub shows code, and HTML, which can have some. Sorted, and none touches another.
fn code_in(text: &str) -> Vec<Range<usize>> {
    let text = with_line_ends(text);
    let options = Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES;
    let mut code: Vec<Range<usize>> = Vec::new();
    // Many tags can stand in one line, and it takes time to find where it ends.
    let mut line = 0..0;
    for (event, place) in Parser::new_ext(&text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) | Event::Code(_) => code.push(place),
            // Such as `<code>`, and what stands behind it is code too.
            Event::InlineHtml(_) if !line.contains(&place.start) => {
                let start = text[..place.start].rfind('\n').map_or(0, |at| at + 1);
                let rest = text[place.end..].find('\n');
                line = start..rest.map_or(text.len(), |at| place.end + at);
                code.push(line.clone());
            }
            _ => {}
        }
    }
    code.sort_unstable_by_key(|place| place.start);
    code.dedup_by(|next, last| {
        let is_together = next.start <= last.end;
        if is_together {
            last.end = last.end.max(next.end);
        }
        is_together
    });
    code
}

/// For GitHub, a lone return ends a line. The parser reads only some of them like that. All
/// places in the text stay the same.
fn with_line_ends(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut out = String::with_capacity(text.len());
    while let Some(c) = chars.next() {
        let is_lone = c == '\r' && chars.peek() != Some(&'\n');
        out.push(if is_lone { '\n' } else { c });
    }
    out
}
